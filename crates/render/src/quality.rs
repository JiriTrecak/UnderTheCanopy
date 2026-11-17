//! Graphics quality settings the player controls: the render scale and which post
//! effects run. The atmosphere decides how an effect looks; these decide whether it runs and
//! at what cost.

/// The renderer's quality settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quality {
    /// Internal resolution over output resolution, [`MIN_RENDER_SCALE`]–1. The scene
    /// renders at the scaled size; the final passes upsample it.
    pub render_scale: f32,
    /// Unsharp-mask strength of the upscale, 0–1 (unused at scale 1).
    pub sharpen: f32,
    /// Bloom where the atmosphere has it.
    pub bloom: bool,
    /// The largest deviation a live model's level of detail may show, in pixels of the
    /// scene (0 draws every model in full).
    pub lod_pixels: f32,
    /// Most pixels the scene may render (0: no limit): lowers the render scale on large
    /// outputs so a preset costs about the same on any display.
    pub max_scene_pixels: u32,
    /// Most scenery lights shown at once (D118): of those whose reach the camera sees, the
    /// nearest to its focus; at most [`MAX_SCENERY_LIGHTS`], which every preset takes.
    pub scenery_lights: u32,
    /// Most pieces of scenery playing their looping effects at once (D118): of those on
    /// screen, the nearest to the eye.
    pub scenery_effects: u32,
    /// Share of the grass's blades drawn (0 none, 1 all; D127).
    pub grass: f32,
    /// The largest side of each sun shadow cascade's map, texels (0: the atmosphere's own).
    pub shadow_cap: u32,
}

/// Room for scenery lights in the frame's light buffer: what the marks' and the effects'
/// lights leave.
pub const MAX_SCENERY_LIGHTS: u32 = (crate::frame::MAX_POINT_LIGHTS
    - crate::effects::MAX_EFFECT_LIGHTS
    - crate::world_ui::MAX_MARK_LIGHTS) as u32;

/// Pieces of scenery playing their looping effects at once, on every preset: twice the
/// flames in the densest view of Warcraft III's Forsaken mine at the farthest game zoom
/// (50), with room (D118).
pub const MAX_SCENERY_EFFECTS: u32 = 112;

pub const MIN_RENDER_SCALE: f32 = 0.5;

impl Default for Quality {
    fn default() -> Self {
        Self {
            render_scale: 1.0,
            sharpen: 0.25,
            bloom: true,
            lod_pixels: DEFAULT_LOD_PIXELS,
            max_scene_pixels: 0,
            scenery_lights: MAX_SCENERY_LIGHTS,
            scenery_effects: MAX_SCENERY_EFFECTS,
            grass: 1.0,
            shadow_cap: 0,
        }
    }
}

/// Projected deviation of levels of detail at the default quality: half a pixel, below
/// what anti-aliased edges show.
pub const DEFAULT_LOD_PIXELS: f32 = 0.5;

impl Quality {
    /// The internal (scene) size for an output of `size`: the render scale, lowered to
    /// keep within the pixel budget.
    pub fn scene_size(&self, size: [u32; 2]) -> [u32; 2] {
        let mut s = self.render_scale.clamp(MIN_RENDER_SCALE, 1.0);
        if self.max_scene_pixels > 0 {
            let pixels = (size[0] as f32 * size[1] as f32).max(1.0);
            s = s
                .min((self.max_scene_pixels as f32 / pixels).sqrt())
                .max(MIN_RENDER_SCALE);
        }
        size.map(|v| ((v as f32 * s).round() as u32).max(1))
    }
}

/// Graphics presets (D42): what each one sets, chosen on first run from the adapter
/// ([`Preset::for_adapter`]). High is today's look; the levels below trade detail for
/// speed on smaller GPUs, Ultra adds detail where it costs little.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preset {
    Low,
    Medium,
    High,
    Ultra,
}

/// 1440 × 810: 75 % of 1080p in each direction.
const MEDIUM_PIXELS: u32 = 1440 * 810;
/// 1152 × 648: 60 % of 1080p in each direction.
const LOW_PIXELS: u32 = 1152 * 648;

impl Preset {
    pub const ALL: [Preset; 4] = [Preset::Low, Preset::Medium, Preset::High, Preset::Ultra];

    /// The renderer's settings of the preset.
    pub fn quality(self) -> Quality {
        let high = Quality::default();
        match self {
            Self::Ultra => Quality {
                lod_pixels: 0.25,
                ..high
            },
            Self::High => high,
            Self::Medium => Quality {
                max_scene_pixels: MEDIUM_PIXELS,
                lod_pixels: 1.5,
                shadow_cap: 2048,
                ..high
            },
            Self::Low => Quality {
                max_scene_pixels: LOW_PIXELS,
                bloom: false,
                lod_pixels: 3.0,
                grass: 0.5,
                shadow_cap: 1024,
                ..high
            },
        }
    }

    /// The preset for a graphics adapter, by its name: Apple's Pro, Max and Ultra chips
    /// and discrete GPUs get High, Apple's base chips (M1–M4; the base M1 is the
    /// reference machine) Medium, other integrated GPUs Low.
    pub fn for_adapter(name: &str, discrete: bool) -> Self {
        let name = name.to_ascii_lowercase();
        if name.contains("apple") {
            if ["pro", "max", "ultra"].iter().any(|t| name.contains(t)) {
                Self::High
            } else {
                Self::Medium
            }
        } else if discrete {
            Self::High
        } else {
            Self::Low
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Ultra => "Ultra",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.label().eq_ignore_ascii_case(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_follow_the_adapter() {
        assert_eq!(Preset::for_adapter("Apple M1", false), Preset::Medium);
        assert_eq!(Preset::for_adapter("Apple M2", false), Preset::Medium);
        assert_eq!(Preset::for_adapter("Apple M1 Pro", false), Preset::High);
        assert_eq!(Preset::for_adapter("Apple M4 Max", false), Preset::High);
        assert_eq!(
            Preset::for_adapter("NVIDIA GeForce RTX 4070", true),
            Preset::High
        );
        assert_eq!(
            Preset::for_adapter("Intel(R) UHD Graphics", false),
            Preset::Low
        );
        assert_eq!(Preset::High.quality(), Quality::default());
        assert_eq!(Preset::parse("medium"), Some(Preset::Medium));
    }

    #[test]
    fn the_scene_size_follows_the_scale_and_the_budget() {
        let q = Quality {
            render_scale: 0.75,
            ..Default::default()
        };
        assert_eq!(q.scene_size([2560, 1600]), [1920, 1200]);
        let tiny = Quality {
            render_scale: 0.1,
            ..Default::default()
        };
        assert_eq!(tiny.scene_size([1000, 500]), [500, 250]);
        // A pixel budget lowers the scale on large outputs only.
        let medium = Preset::Medium.quality();
        assert_eq!(medium.scene_size([1920, 1080]), [1440, 810]);
        assert_eq!(medium.scene_size([1280, 720]), [1280, 720]);
        let [w, h] = medium.scene_size([2560, 1600]);
        assert!((w * h).abs_diff(MEDIUM_PIXELS) < 4000, "{w}×{h}");
    }
}
