//! World fog (D118, the Reforged benchmark's dense mine fog): distance fog in Warcraft
//! III's three styles (linear, exponential, exponential squared) and height fog that
//! fills low ground and chasms while ledges stay clear. A biome opts in with `fog`
//! (`landscape/biomes/<id>.json`) and a map can replace it (`landscape.environment.fog`);
//! without either nothing changes.
//!
//! Every forward surface takes it in `scene_out` (`frame.wgsl`: terrain, scenery, units,
//! water), effects in their premultiplied output
//! (additive light dims by what the fog lets through and never takes the fog's colour),
//! and the sky behind everything takes the fog at its farthest ([`WorldFog::sky`]). The
//! fog of war is applied after it, so unexplored ground stays black. Neither the minimap
//! nor the portrait takes it.
//!
//! The amounts, as the shaders compute them (`world_fog` in `frame.wgsl`), with `d` the
//! distance from the eye and `x = max(d − start, 0)`:
//!
//! - **linear**: `clamp(x / (end − start))`
//! - **exponential**: `1 − exp(−density · x)`
//! - **exponential squared**: `1 − exp(−(density · x)²)`
//!
//! each times `max`. Height fog has density `density` at and below `top` (world metres)
//! and `density · exp(−(y − top) / falloff)` above it, integrated along the view ray
//! exactly (`height_fog_depth`); its amount is `(1 − exp(−depth)) · max`. Height fog lies
//! over the distance fog. Only the GPU applies it; here the fog is resolved into the
//! frame uniform's values.

use canopy_content::look::{Fog, FogBlend, FogOrigin, FogStyle, Hex};
use glam::Vec3;

/// The fog the shaders apply, resolved to linear colour (none by default).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WorldFog {
    /// x: style (0 none, 1 linear, 2 exponential, 3 exponential squared), y: start,
    /// z: end (linear) or density, w: most.
    pub distance: [f32; 4],
    pub distance_color: Vec3,
    /// x: density, y: top, z: falloff, w: most (0: none).
    pub height: [f32; 4],
    pub height_color: Vec3,
    /// Distances count from the camera's focus ([`FogOrigin::Focus`]).
    pub from_focus: bool,
    /// Mixed in display values ([`FogBlend::Display`]).
    pub display: bool,
}

impl WorldFog {
    pub fn of(fog: Option<&Fog>) -> Self {
        let Some(fog) = fog else {
            return Self::default();
        };
        let mut out = Self {
            display: fog.blend == FogBlend::Display,
            ..Self::default()
        };
        if let Some(d) = &fog.distance {
            let (style, shape) = match d.style {
                FogStyle::Linear => (1.0, d.end),
                FogStyle::Exponential => (2.0, d.density),
                FogStyle::ExponentialSquared => (3.0, d.density),
            };
            out.distance = [style, d.start, shape, d.max];
            out.distance_color = d.color.linear();
            out.from_focus = d.from == FogOrigin::Focus;
        }
        if let Some(h) = &fog.height
            && h.density > 0.0
            && h.max > 0.0
        {
            out.height = [h.density, h.top, h.falloff.max(0.1), h.max];
            out.height_color = h
                .color
                .or(fog.distance.map(|d| d.color))
                .map_or(Vec3::ZERO, Hex::linear);
        }
        out
    }

    /// The distance fog's x–w for a camera `focus` metres from what it looks at.
    pub fn distance_for(&self, focus: f32) -> [f32; 4] {
        let mut d = self.distance;
        if self.from_focus && d[0] > 0.0 {
            d[1] += focus;
            // A linear fog's end moves with its start.
            if d[0] < 1.5 {
                d[2] += focus;
            }
        }
        d
    }

    /// The sky behind the world: the distance fog at its farthest, then the height fog's
    /// most (a level ray through low fog never ends).
    pub fn sky(&self, background: Vec3) -> Vec3 {
        let mut c = background;
        if self.distance[0] > 0.0 {
            c = c.lerp(self.distance_color, self.distance[3]);
        }
        if self.height[3] > 0.0 {
            c = c.lerp(self.height_color, self.height[3]);
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fog(json: &str) -> Fog {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn focus_fog_moves_with_the_zoom() {
        let focus = WorldFog::of(Some(&fog(
            r##"{"distance": {"from": "focus", "color": "#000000", "start": 10, "end": 60}}"##,
        )));
        assert_eq!(focus.distance_for(40.0), [1.0, 50.0, 100.0, 1.0]);
        let eye = WorldFog::of(Some(&fog(
            r##"{"distance": {"from": "eye", "color": "#000000", "start": 10, "end": 60}}"##,
        )));
        // Focus is the default.
        let unset = WorldFog::of(Some(&fog(
            r##"{"distance": {"color": "#000000", "start": 10, "end": 60}}"##,
        )));
        assert_eq!(unset.distance_for(40.0), focus.distance_for(40.0));
        assert_eq!(eye.distance_for(40.0), eye.distance);
    }

    #[test]
    fn no_fog_leaves_the_sky() {
        let c = Vec3::new(0.2, 0.4, 0.6);
        assert_eq!(WorldFog::of(None).sky(c), c);
    }

    #[test]
    fn fog_is_checked() {
        assert!(
            fog(r##"{"distance": {"color": "#000000", "start": 50, "end": 20}}"##)
                .validate()
                .is_err()
        );
        assert!(
            fog(r##"{"height": {"top": 0, "falloff": 2, "density": 0.1}}"##)
                .validate()
                .is_err()
        );
        assert!(fog(
            r##"{"distance": {"style": "exponentialSquared", "color": "#3c463c", "density": 0.02},
                 "height": {"top": 0, "falloff": 2, "density": 0.1}}"##
        )
        .validate()
        .is_ok());
    }
}
