//! The lights the map's scenery gives (D118): torches, lanterns, glowing pools. A map may
//! place hundreds (Warcraft III's mine has 576); each frame only those whose reach the
//! camera sees are kept, the nearest to the camera's focus first up to the preset's
//! budget ([`crate::quality::Quality::scenery_lights`]), in their map order so a surface
//! sums them as it would all of them. Lights that flicker waver here, from the render
//! time alone: presentation, never the simulation.

use crate::frame::PointLight;
use glam::{Vec3, Vec4};

/// A light of the map's scenery, placed once when the world loads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapLight {
    pub light: PointLight,
    /// Share of its intensity it dips by at most, 0–1 (0: steady).
    pub flicker: f32,
    /// Wavers about this many times a second.
    pub rate: f32,
    /// Its own phase: lights never waver together.
    pub seed: u32,
}

impl MapLight {
    pub fn steady(light: PointLight) -> Self {
        Self {
            light,
            flicker: 0.0,
            rate: 0.0,
            seed: 0,
        }
    }

    /// The light at `seconds` of render time.
    pub fn at(&self, seconds: f32) -> PointLight {
        if self.flicker <= 0.0 {
            return self.light;
        }
        let strength = 1.0 - self.flicker.min(1.0) * dip(self.seed, self.rate, seconds);
        PointLight {
            color: self.light.color.map(|c| c * strength),
            ..self.light
        }
    }
}

/// How far a flame wavers at `seconds`, 0–1: three detuned waves with phases from
/// `seed`, so it never repeats visibly. Phases are taken in f64 so a long session keeps
/// them smooth.
fn dip(seed: u32, rate: f32, seconds: f32) -> f32 {
    let hash = |k: u32| {
        let mut n = seed ^ k.wrapping_mul(0x9e37_79b9);
        n = (n ^ (n >> 16)).wrapping_mul(0x045d_9f3b);
        n = (n ^ (n >> 16)).wrapping_mul(0x045d_9f3b);
        f64::from(n ^ (n >> 16)) / f64::from(u32::MAX)
    };
    let tau = std::f64::consts::TAU;
    let t = f64::from(seconds) * f64::from(rate.max(0.0));
    let wave = |k: u32, speed: f64, weight: f64| {
        let phase = (t * speed + hash(k)).rem_euclid(1.0) * tau;
        weight * phase.sin()
    };
    let w = wave(1, 1.0, 0.5) + wave(2, 1.73, 0.3) + wave(3, 2.91, 0.2);
    (0.5 + 0.5 * w).clamp(0.0, 1.0) as f32
}

/// Whether a sphere touches the view of `planes` (normalised, inside positive).
fn in_view(planes: &[Vec4; 6], center: Vec3, radius: f32) -> bool {
    planes
        .iter()
        .all(|p| p.truncate().dot(center) + p.w >= -radius)
}

/// What the camera sees of the map's lights: at most `budget` of those whose reach
/// touches the view of `planes`, nearest to `focus` first, written to `out` in their map
/// order at `seconds`. `scratch` keeps its room between frames.
pub fn select(
    lights: &[MapLight],
    planes: &[Vec4; 6],
    focus: Vec3,
    budget: usize,
    seconds: f32,
    scratch: &mut Vec<(f32, u32)>,
    out: &mut Vec<PointLight>,
) {
    let _span = tracing::trace_span!("scenery_lights").entered();
    scratch.clear();
    for (i, l) in lights.iter().enumerate() {
        let center = Vec3::from_array(l.light.position);
        let range = l.light.range;
        if range <= 0.0 || l.light.color == [0.0; 3] || !in_view(planes, center, range) {
            continue;
        }
        // The nearest edge of its reach to the focus.
        let distance = (center.distance(focus) - range).max(0.0);
        scratch.push((distance, i as u32));
    }
    if scratch.len() > budget {
        scratch.select_nth_unstable_by(budget, |a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        scratch.truncate(budget);
    }
    scratch.sort_unstable_by_key(|&(_, i)| i);
    out.extend(scratch.iter().map(|&(_, i)| lights[i as usize].at(seconds)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{CameraView, frustum_planes};

    fn light(x: f32, z: f32, range: f32) -> MapLight {
        MapLight::steady(PointLight {
            position: [x, 1.0, z],
            range,
            color: [1.0, 0.5, 0.2],
            pad: 0.0,
        })
    }

    #[test]
    fn only_lights_reaching_the_view_count_nearest_first_in_map_order() {
        let view = CameraView::look_at(
            Vec3::new(0.0, 30.0, 20.0),
            Vec3::ZERO,
            0.8,
            16.0 / 9.0,
            0.5,
            500.0,
        );
        let planes = frustum_planes(view.view_projection);
        let lights = [
            light(0.0, 0.0, 4.0),
            // Far behind the camera: out of view.
            light(0.0, 400.0, 4.0),
            light(6.0, 0.0, 4.0),
            light(-3.0, 0.0, 4.0),
        ];
        let (mut scratch, mut out) = (Vec::new(), Vec::new());
        select(
            &lights,
            &planes,
            view.target,
            8,
            0.0,
            &mut scratch,
            &mut out,
        );
        let xs: Vec<f32> = out.iter().map(|l| l.position[0]).collect();
        assert_eq!(xs, [0.0, 6.0, -3.0]);
        out.clear();
        select(
            &lights,
            &planes,
            view.target,
            2,
            0.0,
            &mut scratch,
            &mut out,
        );
        let xs: Vec<f32> = out.iter().map(|l| l.position[0]).collect();
        assert_eq!(xs, [0.0, -3.0]);
    }

    #[test]
    fn flicker_dips_within_its_amount_and_steady_lights_hold() {
        let steady = light(0.0, 0.0, 4.0);
        assert_eq!(steady.at(12.5), steady.light);
        let torch = MapLight {
            flicker: 0.4,
            rate: 6.0,
            seed: 7,
            ..steady
        };
        let mut seen = (f32::MAX, f32::MIN);
        for k in 0..400 {
            let c = torch.at(k as f32 * 0.013).color[0];
            seen = (seen.0.min(c), seen.1.max(c));
        }
        assert!(seen.0 >= 0.6 - 1e-5 && seen.1 <= 1.0 + 1e-5, "{seen:?}");
        assert!(seen.1 - seen.0 > 0.15, "it wavers: {seen:?}");
        // The same time, the same light.
        assert_eq!(torch.at(3.25), torch.at(3.25));
    }
}
