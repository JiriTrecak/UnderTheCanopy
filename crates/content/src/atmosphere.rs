//! Atmospheres (D118): how a place feels, apart from what it is made of (its biome).
//! `landscape/atmospheres/*.json`, id `atmosphere.<name>`, layered across packages like
//! other content. A biome names its default atmosphere; a map may choose another and
//! override single fields (`map::look`). The renderer reads the same documents
//! (`canopy_render::look`, which also checks the ranges and the daylight profile when a
//! look loads); this type gives them their schema and the content check.

use crate::map::WeatherKind;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

/// An atmosphere: light over the day, canopy shade, grade and post effects, haze and fog,
/// and a default weather.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AtmosphereFile {
    /// `atmosphere.<name>`.
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// The atmosphere it derives from (D124): this file holds only its differences,
    /// merged over the base's document (objects field by field, `null` removes).
    pub base: Option<String>,
    /// A daylight profile of `config/lighting.json` by name, or the atmosphere's own
    /// light over the day (D124).
    pub daylight: DaylightChoice,
    pub light: Light,
    /// The dappled shade of the crowns overhead.
    pub canopy: Canopy,
    /// The finish, in display space.
    pub grade: Grade,
    /// Bloom of highlights; none when absent. Disabled (D121): contributes almost nothing in our looks; kept so it need not be rebuilt; do not use without a reason.
    pub bloom: Option<Bloom>,
    /// Screen-space contact shading.
    pub contact: Contact,
    /// Volumetric haze and light shafts in canopy openings.
    pub shafts: Shafts,
    /// Distance haze over the floor and forest beyond the map.
    pub haze: Haze,
    /// Distance and height fog over the whole world; none when absent.
    pub fog: Option<Fog>,
    /// The weather of maps that set none.
    pub weather: Option<WeatherKind>,
}

/// A daylight profile by name, or the light over the day written into the atmosphere.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum DaylightChoice {
    Profile(String),
    Own(OwnDaylight),
}

/// An atmosphere's own light over the day: keys by ascending hour, blended linearly in
/// light between them and wrapping at midnight (Warcraft III's rigs are about eight keys
/// a day). A key naming a mood holds from `hour` until `until`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OwnDaylight {
    pub keys: Vec<DaylightKey>,
}

/// The light at an hour; a mood when named.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaylightKey {
    /// 0–24.
    pub hour: f64,
    /// The hour its light holds until (wrapping past midnight).
    pub until: Option<f64>,
    /// night, dawn, day, dusk, or static (a frozen clock).
    pub mood: Option<String>,
    pub sun: DaylightColor,
    pub ambient: DaylightColor,
    pub sky: DaylightColor,
}

/// 0–255 sRGB and an intensity, 0–10.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DaylightColor {
    pub rgb: [f64; 3],
    pub multiplier: f64,
}

/// The moods a key may name.
pub const MOODS: [&str; 5] = ["night", "dawn", "day", "dusk", "static"];

/// Most atmospheres in a chain of `base`s.
const MAX_BASES: usize = 8;

/// The document of atmosphere `id` among `raw` (by id, as written) with the atmospheres
/// it derives from merged under it, without `base`.
pub fn resolve(
    raw: &std::collections::BTreeMap<String, serde_json::Value>,
    id: &str,
) -> Result<serde_json::Value, String> {
    let find = |id: &str| {
        raw.get(id)
            .cloned()
            .ok_or_else(|| format!("unknown atmosphere {id}"))
    };
    let mut chain = vec![find(id)?];
    while let Some(base) = chain
        .last_mut()
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|o| o.remove("base"))
    {
        let base = base
            .as_str()
            .ok_or("base must be an atmosphere id")?
            .to_owned();
        if chain.len() > MAX_BASES {
            return Err(format!("more than {MAX_BASES} bases (a cycle?) at {base}"));
        }
        chain.push(find(&base)?);
    }
    let mut document = chain.pop().unwrap_or_default();
    while let Some(top) = chain.pop() {
        crate::package::layer::merge(&mut document, &top);
    }
    Ok(document)
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Light {
    /// `#rrggbb` over the daylight palette's sun.
    pub sun_tint: String,
    pub sun_strength: f64,
    /// Degrees the sun's orbit turns about the vertical.
    pub sun_direction: f64,
    /// Elevation scale (60: the orbit as it is).
    pub sun_height: f64,
    pub ambient_tint: String,
    pub ambient_strength: f64,
    pub sky_tint: String,
    pub fill_strength: f64,
    /// Shadow filter radius in shadow-map texels.
    pub shadow_softness: f64,
    /// The sun's apparent width in degrees, 0–12: shadows are as sharp as
    /// `shadowSoftness` where they touch their caster and widen with the distance to
    /// it. Absent or 0: one width everywhere.
    pub shadow_spread: Option<f64>,
    /// How dark the terrain's canyons are, 0–32: ambient and sky light fall towards
    /// `canyonShadeTint` where walls, banks and hills hide the sky; the sun and its
    /// shadows stay. Absent or 0: none.
    pub canyon_shade: Option<f64>,
    /// `#rrggbb` the ambient light turns into where no sky is seen: its brightness times
    /// this colour (black when absent).
    pub canyon_shade_tint: Option<String>,
    /// Rime on the scenery, 0–1.
    pub frost: Option<f64>,
    /// Metres over a giant's base above which it casts no shadow (75 when absent).
    pub shadow_ceiling: Option<f64>,
    /// A key and fill of their own on live models (units, buildings), instead of the
    /// main light, as Warcraft III's unit light rig (D121); absent, they are lit as
    /// everything else.
    pub units: Option<UnitLight>,
    /// Share of the environment's sky light and reflections surfaces take, 0–4 (1 when
    /// absent); they follow the ambient's tint and strength and the hour (D121).
    pub environment_strength: Option<f64>,
    /// The Unreal lighting model under trial (docs/renderer.md, the Unreal lighting model, D182): when set, it alone
    /// lights the frame and the rest of `light` is ignored.
    pub unreal: Option<UnrealLight>,
}

/// Unreal's lighting terms (under trial): one directional light in lux, one sky light,
/// a fixed exposure; colours linear.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnrealLight {
    /// Unit vector towards the sun, in the world's frame.
    pub sun_direction: [f64; 3],
    pub sun_color: [f64; 3],
    /// Lux.
    pub sun_intensity: f64,
    /// The sky light's radiance as an upward face sees it.
    pub sky_color: [f64; 3],
    pub sky_intensity: f64,
    /// The lower hemisphere's radiance (Unreal's `LowerHemisphereColor`).
    pub lower_color: Option<[f64; 3]>,
    /// The sky light as 9 spherical-harmonic coefficients (rgb each), before `sky_intensity`.
    pub sky_sh: Option<Vec<[f64; 3]>>,
    /// Scene light times this before the tone mapper.
    pub exposure: f64,
    /// The average brightness reflections are normalised by (Unreal's reflection captures' and
    /// sky light's, composited): reflections scale with a surface's indirect light over this.
    pub reflection_average: Option<f64>,
    /// Unreal's screen-space ambient occlusion, with its post-process settings.
    pub ambient_occlusion: Option<UnrealOcclusion>,
    /// The stationary sun's dynamic shadow distance, metres: inside it every surface takes
    /// the live shadow map, beyond it lightmapped ones their baked shadow. None: baked
    /// shadows wherever a surface has one.
    pub dynamic_shadow_distance: Option<f64>,
    /// How ground out of sight is shown (in place of the game's own fog of war look).
    pub fog_of_war: Option<UnrealFogOfWar>,
    /// The sun's live shadows as Unreal's cascades, out to `dynamic_shadow_distance`.
    pub shadow_cascades: Option<UnrealCascades>,
    /// What follows the tone mapper: Unreal's FXAA, then a luma sharpen.
    pub finish: Option<UnrealFinish>,
}

/// Unreal's cascaded shadow maps for its directional light: two cascades, the split at
/// 1 / (1 + `exponent`) of the dynamic shadow distance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnrealCascades {
    /// Texels across each cascade's map (512 to 4096).
    pub resolution: u32,
    /// Unreal's `CascadeDistributionExponent`.
    pub exponent: f64,
    /// The share of the near cascade's length it crosses into the far one over
    /// (`CascadeTransitionFraction` x `r.Shadow.CSM.TransitionScale`).
    pub transition: f64,
}

/// The passes after the tone mapper: Unreal's FXAA (its console variant) on the display
/// colour, then a luma sharpen held back where neighbouring depths differ.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnrealFinish {
    pub sharpen_intensity: f64,
    pub sharpen_clamp: f64,
    pub sharpen_relaxation: f64,
    /// Centimetres of depth between neighbours at which the sharpening is still whole.
    pub sharpen_depth_threshold: f64,
}

/// A fog of war on the scene's light: out of sight it becomes
/// saturate(0.8 x light + 0.1) x `color`, a quarter desaturated, before the tone mapper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnrealFogOfWar {
    pub color: [f64; 3],
    /// Metres between the 16 rings the sight's edge is blurred over.
    pub ring: f64,
    /// Metres one repeat of the edge's drifting noise covers.
    pub noise_tile: f64,
    /// The fog's strength multiplier and sum: the scene's own share
    /// is saturate(multiplier x the display-encoded sight + sum), so a sum above 0 lets the
    /// scene through everywhere.
    pub strength_multiplier: f64,
    pub strength_sum: f64,
}

/// Unreal's ambient occlusion settings (its post-process volume's names).
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnrealOcclusion {
    pub intensity: f64,
    pub radius: f64,
    pub power: f64,
    pub bias: f64,
    pub fade_distance: f64,
    pub fade_radius: f64,
    pub mip_blend: f64,
    pub mip_scale: f64,
    pub mip_threshold: f64,
    /// Unreal's quality, 0 to 100 (the volume's, capped by the player's setting): above 70
    /// three levels with six directions, else two with three at the picture's own level.
    /// 100 when absent.
    pub quality: Option<f64>,
}

/// The light on units and buildings alone: a key and a fill described like the sun and
/// the ambient, following the hour as they do.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitLight {
    /// `#rrggbb` over the daylight palette's sun.
    pub key_tint: String,
    /// As `sunStrength`, 0–6.
    pub key_strength: f64,
    /// Degrees the key's orbit turns about the vertical; the sun's when absent.
    pub key_direction: Option<f64>,
    /// The key's elevation scale (60: the orbit as it is); the sun's when absent. With
    /// neither, the key is the sun and takes its shadows and the canopy's shade.
    pub key_height: Option<f64>,
    /// `#rrggbb` over the daylight palette's ambient.
    pub fill_tint: String,
    /// As `ambientStrength`, 0–6: flat, from every side.
    pub fill_strength: f64,
    /// Whether key and fill follow the hour (true when absent); false holds noon's.
    pub follows_daylight: Option<bool>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Canopy {
    pub height: f64,
    pub scale: f64,
    pub coverage: f64,
    pub softness: f64,
    /// How much sun the crowns take (0: no canopy).
    pub strength: f64,
    /// Share of the shade that falls on the sky's light too (1 when absent).
    pub sky_shade: Option<f64>,
    pub sway: f64,
    pub speed: f64,
    /// The sun dimmed by moving clouds, 0–1 (0 when absent). Disabled (D121): contributes almost nothing in our looks; kept so it need not be rebuilt; do not use without a reason.
    pub cloud_shadow: Option<f64>,
    pub seed: u32,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Grade {
    pub exposure: f64,
    pub contrast: f64,
    pub saturation: f64,
    /// Knee of the highlight shoulder; 0 clips.
    pub highlight_shoulder: f64,
    /// Split toning. Disabled (D121): every shipped atmosphere sets `split_strength` 0; kept
    /// so it need not be rebuilt; do not use without a reason.
    pub shadow_tint: String,
    pub highlight_tint: String,
    pub split_strength: f64,
    pub vignette: f64,
    /// A colour look-up table blended over the grade (the Unreal model: on the tone curve's
    /// log-encoded input, as Unreal's `ColorGradingLUT`).
    pub lut: Option<GradeLut>,
}

/// A 16³ colour look-up table: `rgb` is 4096 `rrggbb` entries, red fastest, then green,
/// then blue; `intensity` 0–1 blends it over the identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GradeLut {
    pub intensity: f64,
    pub rgb: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bloom {
    pub strength: f64,
    pub threshold: f64,
    pub knee: f64,
    pub radius: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub strength: f64,
    pub radius: f64,
    pub bias: f64,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Shafts {
    pub enabled: bool,
    pub color: String,
    pub sun_tint: Option<String>,
    pub density: f64,
    pub shaft_density: f64,
    pub base_height: f64,
    pub height_falloff: f64,
    pub sun_strength: f64,
    pub noise_scale: f64,
    pub noise_strength: f64,
    pub drift_speed: f64,
    /// Share kept at RTS pitches (1 when absent).
    pub overhead_strength: Option<f64>,
    /// Elevation of the shafts in degrees when steeper than the sun.
    pub shaft_elevation: Option<f64>,
    /// Drift of the mist noise (x, z).
    pub wind: Option<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Haze {
    pub color: String,
    pub start: f64,
    pub end: f64,
}

/// Distance fog, height fog, either or both.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fog {
    pub distance: Option<DistanceFog>,
    pub height: Option<HeightFog>,
    /// Whether its colours darken and tint with the hour's light (true when absent; the
    /// colours are as authored by day). False for fog that glows by itself.
    pub follows_daylight: Option<bool>,
    /// How surfaces mix with it: `display` (display values, as Warcraft III, the
    /// default: a fogged dark place stays dark) or `linear` (in light, which lifts dark
    /// places).
    pub blend: Option<FogBlend>,
}

/// How surfaces mix with the fog.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FogBlend {
    Linear,
    #[default]
    Display,
}

/// How distance fog thickens (Warcraft III's styles).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FogStyle {
    /// From none at `start` to full at `end`.
    #[default]
    Linear,
    /// Thick near, a long tail: `1 − exp(−density · x)`.
    Exponential,
    /// Clear near, then a wall: `1 − exp(−(density · x)²)`.
    ExponentialSquared,
}

/// Where distance fog counts from.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FogOrigin {
    /// The eye, as Warcraft III does: zooming out fogs more of the view.
    Eye,
    /// The camera's focus (the default): distances count past the eye's distance to
    /// what it looks at, so the view fogs the same at every zoom.
    #[default]
    Focus,
}

/// Fog by distance from the eye.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DistanceFog {
    /// Linear when absent.
    pub style: Option<FogStyle>,
    /// `focus` when absent.
    pub from: Option<FogOrigin>,
    /// `#rrggbb`.
    pub color: String,
    /// Metres from the eye where it begins (0 when absent).
    pub start: Option<f64>,
    /// Linear: metres from the eye where it is full.
    pub end: Option<f64>,
    /// Exponential styles: thickness per metre past `start` (about 3 / the distance of
    /// 95% fog for exponential, 1.7 / it for exponential squared).
    pub density: Option<f64>,
    /// Most fog, 0–1 (1 when absent): what the farthest ground and the sky take.
    pub max: Option<f64>,
}

/// Fog lying low: densest at and below `top`, thinning upward.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeightFog {
    /// `#rrggbb`; the distance fog's colour when absent.
    pub color: Option<String>,
    /// World height (metres) at and below which it is densest; cliff level n stands at
    /// 3n metres.
    pub top: f64,
    /// Metres above `top` over which its density falls to a third.
    pub falloff: f64,
    /// Thickness per metre of view where densest.
    pub density: f64,
    /// Most fog, 0–1 (1 when absent).
    pub max: Option<f64>,
}

/// Whether `text` is `#rrggbb`.
pub fn is_hex_color(text: &str) -> bool {
    text.strip_prefix('#')
        .is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Collected problems: (location, message).
#[derive(Debug, Default)]
pub(crate) struct Check {
    pub problems: Vec<(String, String)>,
}

impl Check {
    pub fn color(&mut self, at: &str, color: Option<&str>) {
        if let Some(c) = color.filter(|c| !is_hex_color(c)) {
            self.problems
                .push((at.to_string(), format!("{c:?} is not #rrggbb")));
        }
    }

    pub fn range(&mut self, at: &str, value: Option<f64>, min: f64, max: f64) {
        if let Some(v) = value.filter(|v| !(v.is_finite() && (min..=max).contains(v))) {
            self.problems.push((
                at.to_string(),
                format!("must be within {min}–{max}, got {v}"),
            ));
        }
    }
}

impl AtmosphereFile {
    /// What the types cannot say: colours, the fog's ranges and shape.
    pub fn problems(&self) -> Vec<(String, String)> {
        let mut c = Check::default();
        let l = &self.light;
        for (at, color) in [
            ("light.sunTint", &l.sun_tint),
            ("light.ambientTint", &l.ambient_tint),
            ("light.skyTint", &l.sky_tint),
            ("grade.shadowTint", &self.grade.shadow_tint),
            ("grade.highlightTint", &self.grade.highlight_tint),
            ("shafts.color", &self.shafts.color),
            ("haze.color", &self.haze.color),
        ] {
            c.color(at, Some(color));
        }
        c.color("shafts.sunTint", self.shafts.sun_tint.as_deref());
        c.color("light.canyonShadeTint", l.canyon_shade_tint.as_deref());
        if let DaylightChoice::Own(own) = &self.daylight {
            if own.keys.is_empty() {
                c.problems
                    .push(("daylight.keys".into(), "needs at least one key".into()));
            }
            for (i, key) in own.keys.iter().enumerate() {
                let at = format!("daylight.keys.{i}");
                c.range(&format!("{at}.hour"), Some(key.hour), 0.0, 23.999);
                c.range(&format!("{at}.until"), key.until, 0.0, 24.0);
                if let Some(mood) = key.mood.as_deref().filter(|m| !MOODS.contains(m)) {
                    c.problems.push((
                        format!("{at}.mood"),
                        format!("{mood:?} is none of {}", MOODS.join(", ")),
                    ));
                }
                for (name, color) in [("sun", key.sun), ("ambient", key.ambient), ("sky", key.sky)]
                {
                    c.range(
                        &format!("{at}.{name}.multiplier"),
                        Some(color.multiplier),
                        0.0,
                        10.0,
                    );
                    if color.rgb.iter().any(|v| !(0.0..=255.0).contains(v)) {
                        c.problems
                            .push((format!("{at}.{name}.rgb"), "components are 0–255".into()));
                    }
                }
            }
            // Order and holds are checked with the renderer's reading when the look loads.
            if own.keys.windows(2).any(|w| w[0].hour >= w[1].hour) {
                c.problems
                    .push(("daylight.keys".into(), "keys need increasing hours".into()));
            }
        }
        if let Some(u) = &l.units {
            c.color("light.units.keyTint", Some(&u.key_tint));
            c.color("light.units.fillTint", Some(&u.fill_tint));
            c.range("light.units.keyStrength", Some(u.key_strength), 0.0, 6.0);
            c.range("light.units.fillStrength", Some(u.fill_strength), 0.0, 6.0);
            c.range("light.units.keyDirection", u.key_direction, -180.0, 180.0);
            c.range("light.units.keyHeight", u.key_height, 15.0, 85.0);
        }
        if let Some(f) = &self.fog {
            if let Some(d) = &f.distance {
                c.color("fog.distance.color", Some(&d.color));
                c.range("fog.distance.max", d.max, 0.0, 1.0);
                if d.style.unwrap_or_default() == FogStyle::Linear
                    && d.end.is_none_or(|end| end <= d.start.unwrap_or(0.0))
                {
                    c.problems.push((
                        "fog.distance.end".into(),
                        "linear fog must end after it starts".into(),
                    ));
                }
            }
            if let Some(h) = &f.height {
                c.color("fog.height.color", h.color.as_deref());
                c.range("fog.height.falloff", Some(h.falloff), 0.1, 1000.0);
                c.range("fog.height.max", h.max, 0.0, 1.0);
                if h.color.is_none() && f.distance.is_none() {
                    c.problems.push((
                        "fog.height.color".into(),
                        "height fog needs a colour when there is no distance fog".into(),
                    ));
                }
            }
        }
        if !(self.haze.start >= 0.0 && self.haze.end > self.haze.start) {
            c.problems
                .push(("haze".into(), "haze must end after it starts".into()));
        }
        c.problems
    }
}
