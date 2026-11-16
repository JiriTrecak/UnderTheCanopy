//! Lighting environment: the data in `config/` (lighting and one file per biome) and the
//! values the shaders use, derived from it for an hour of the day.
//!
//! The configuration reproduces the old game's outdoor look (its `biomes.ts`,
//! `environment/*` and `sky.ts`; D30). Every number lives in the JSON files; this module
//! only knows how they combine:
//!
//! - **Daylight**: two palettes (day, night) per profile, held between the phases and
//!   blended with a smoothstep at dawn and dusk. A biome's light tints and scales them.
//! - **Sun direction**: the stylised clock orbit (azimuth −45° at noon, elevation
//!   50° + 10°·cos 2φ), turned by the biome's `sunDirection` and with its elevation scaled
//!   by `sunHeight / 60`.
//! - **Ambient**: a flat ambient term, a sky/ground hemisphere, the ground probe that
//!   terrain uses (the old reflection cube's last mip) and the environment irradiance as
//!   9 spherical-harmonic coefficients.
//! - **Grade**: the biome finish, baked into one colour lookup volume.

use glam::Vec3;
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

/// Folder of the configuration, relative to the data folder.
pub const CONFIG_FOLDER: &str = "config";
/// Global lighting file inside [`CONFIG_FOLDER`].
pub const LIGHTING_FILE: &str = "lighting.json";
/// Biome files: `base/landscape/biomes/<biome id>.json` (the base package's).
pub const BIOMES_FOLDER: &str = "base/landscape/biomes";

/// A configuration problem: file and message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{file}: {message}")]
pub struct ConfigError {
    pub file: String,
    pub message: String,
}

/// `#rrggbb`, sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hex(pub [u8; 3]);

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        parse_hex(&text).ok_or_else(|| serde::de::Error::custom(format!("{text:?} is not #rrggbb")))
    }
}

fn parse_hex(text: &str) -> Option<Hex> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok();
    Some(Hex([byte(0)?, byte(1)?, byte(2)?]))
}

impl Hex {
    /// Linear RGB.
    pub fn linear(self) -> Vec3 {
        Vec3::from_array(self.0.map(|c| srgb_to_linear(f32::from(c) / 255.0)))
    }

    /// Display (sRGB-encoded) RGB in 0–1.
    pub fn display(self) -> Vec3 {
        Vec3::from_array(self.0.map(|c| f32::from(c) / 255.0))
    }
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

// --- config/lighting.json ------------------------------------------------------------

/// Settings shared by every atmosphere (`config/lighting.json`, kept minimal by D121).
/// Nothing here lights a place by itself: the palettes are what an atmosphere's tints
/// and strengths scale over the hours, the ground probe is how terrain takes the
/// atmosphere's ambient, and the environment is the shape of its sky light (scaled by
/// its ambient and `environmentStrength`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LightingConfig {
    /// Day and night palettes per daylight profile.
    pub daylight: BTreeMap<String, Daylight>,
    pub phases: Phases,
    /// The share of the atmosphere's ambient terrain takes by its normal (up, horizon,
    /// down): flat ground about 0.74, cliffs 0.56 (the old reflection cube's last mip).
    pub ground_probe: GroundProbe,
    pub environment: EnvironmentProbe,
    pub shadow: ShadowConfig,
    /// How the light is toned at dawn, dusk and by night (none: as the palettes give it).
    #[serde(default)]
    pub toning: Option<Toning>,
}

/// A daylight profile: either a day and a night look, held between the phases and toned
/// through the day, or keys through the day (Warcraft III's day/night rigs are about eight
/// keys a day), blended linearly between them and wrapping at midnight, untoned: the keys
/// carry their own colour.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Daylight {
    #[serde(default)]
    pub day: Option<DaytimeLook>,
    #[serde(default)]
    pub night: Option<DaytimeLook>,
    /// Keys by ascending hour (0–24); a single key holds all day.
    #[serde(default)]
    pub keys: Vec<DaylightKey>,
}

/// The light at one hour of a keyed profile: a mood (D124) when it is named, held from
/// `hour` until `until` (wrapping past midnight) and blended into the next key over the
/// transition between them; an extra key otherwise.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DaylightKey {
    pub hour: f32,
    /// The hour its light holds until (none: the key is a moment).
    #[serde(default)]
    pub until: Option<f32>,
    /// Its mood's name (night, dawn, day, dusk, or static for a frozen clock).
    #[serde(default)]
    pub mood: Option<String>,
    pub ambient: DaytimeColor,
    pub sky: DaytimeColor,
    pub sun: DaytimeColor,
}

/// The moods an atmosphere's keys may name (D124).
pub const MOODS: [&str; 5] = ["night", "dawn", "day", "dusk", "static"];

/// Hours from `from` forward to `to`, wrapping past midnight (0–24).
pub fn hours_between(from: f32, to: f32) -> f32 {
    (to - from).rem_euclid(24.0)
}

/// A profile of `config/lighting.json` by name, or the light over the day written into
/// the atmosphere itself (D124): moods and extra keys the atmosphere workbench edits.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum DaylightChoice {
    Profile(String),
    Own(Daylight),
}

impl DaylightChoice {
    /// The profile it is, from `lighting` when named.
    pub fn profile<'a>(&'a self, lighting: &'a LightingConfig) -> Option<&'a Daylight> {
        match self {
            Self::Profile(name) => lighting.daylight.get(name),
            Self::Own(daylight) => Some(daylight),
        }
    }
}

impl From<&str> for DaylightChoice {
    fn from(name: &str) -> Self {
        Self::Profile(name.to_owned())
    }
}

/// A profile's light at an hour: linear colour and multiplier of sun, ambient and sky.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DaylightSample {
    pub sun: (Vec3, f32),
    pub ambient: (Vec3, f32),
    pub sky: (Vec3, f32),
}

impl Daylight {
    /// A profile of a day and a night look.
    pub fn phased(day: DaytimeLook, night: DaytimeLook) -> Self {
        Self {
            day: Some(day),
            night: Some(night),
            keys: Vec::new(),
        }
    }

    /// The light at `hour`: the phased looks blended and toned, or the keys blended.
    pub fn at(&self, phases: &Phases, toning: Option<&Toning>, hour: f32) -> DaylightSample {
        if !self.keys.is_empty() {
            return self.keyed(hour);
        }
        let (Some(day), Some(night)) = (&self.day, &self.night) else {
            return DaylightSample::DARK;
        };
        let t = night_weight(phases, hour);
        let mix = |a: &DaytimeColor, b: &DaytimeColor| {
            (
                a.linear().lerp(b.linear(), t),
                a.multiplier + (b.multiplier - a.multiplier) * t,
            )
        };
        let mut sample = DaylightSample {
            sun: mix(&day.sun, &night.sun),
            ambient: mix(&day.ambient, &night.ambient),
            sky: mix(&day.sky, &night.sky),
        };
        // Toned through the day: warm at dawn and dusk, cold and dim by night.
        if let Some(toning) = toning {
            let (dawn, dusk, night) = tone_weights(hour);
            let tone = |c: Vec3, pick: fn(&Tone) -> [f32; 3]| {
                let lerp = |w: f32, m: [f32; 3]| Vec3::ONE.lerp(Vec3::from_array(m), w);
                c * lerp(dawn, pick(&toning.dawn))
                    * lerp(dusk, pick(&toning.dusk))
                    * lerp(night, pick(&toning.night))
            };
            sample.sun.0 = tone(sample.sun.0, |t| t.sun);
            sample.ambient.0 = tone(sample.ambient.0, |t| t.ambient);
            sample.sky.0 = tone(sample.sky.0, |t| t.sky);
        }
        sample
    }

    /// The light at noon as authored: the day look untoned, or the keys at 12:00. What the
    /// environment's light is authored against and what a unit light held at noon takes.
    pub fn noon(&self) -> DaylightSample {
        match &self.day {
            Some(day) if self.keys.is_empty() => DaylightSample {
                sun: (day.sun.linear(), day.sun.multiplier),
                ambient: (day.ambient.linear(), day.ambient.multiplier),
                sky: (day.sky.linear(), day.sky.multiplier),
            },
            _ => self.keyed(12.0),
        }
    }

    /// The keys as moments by ascending hour: a held key is two, at its start and its end.
    pub fn moments(&self) -> Vec<(f32, &DaylightKey)> {
        let mut out: Vec<(f32, &DaylightKey)> = Vec::with_capacity(self.keys.len() * 2);
        for key in &self.keys {
            out.push((wrap_hour(key.hour), key));
            if let Some(until) = key.until
                && hours_between(key.hour, until) > 0.0
            {
                out.push((wrap_hour(until), key));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// Why the keys cannot be read: their hours out of order, or holds overlapping the
    /// next key.
    pub fn key_problem(&self) -> Option<String> {
        if self.keys.windows(2).any(|w| w[0].hour >= w[1].hour)
            || self.keys.iter().any(|k| !(0.0..24.0).contains(&k.hour))
        {
            return Some("keys need increasing hours within 0–24".into());
        }
        if let Some(k) = self
            .keys
            .iter()
            .find(|k| k.until.is_some_and(|u| !(0.0..=24.0).contains(&u)))
        {
            return Some(format!("a key at {} holds past 0–24", k.hour));
        }
        if let Some(k) = self
            .keys
            .iter()
            .find(|k| k.mood.as_deref().is_some_and(|m| !MOODS.contains(&m)))
        {
            return Some(format!(
                "mood {:?} is none of {}",
                k.mood.as_deref().unwrap_or_default(),
                MOODS.join(", ")
            ));
        }
        // Each key's hold ends before the next key starts (wrapping).
        let n = self.keys.len();
        let held: f32 = self
            .keys
            .iter()
            .map(|k| k.until.map_or(0.0, |u| hours_between(k.hour, u)))
            .sum();
        for (i, key) in self.keys.iter().enumerate() {
            let Some(until) = key.until else { continue };
            let next = &self.keys[(i + 1) % n];
            let gap = if n == 1 {
                24.0
            } else {
                hours_between(key.hour, next.hour)
            };
            if hours_between(key.hour, until) >= gap && !(n == 1 && held <= 24.0) {
                return Some(format!(
                    "the key at {} holds into the next key at {}",
                    key.hour, next.hour
                ));
            }
        }
        None
    }

    fn keyed(&self, hour: f32) -> DaylightSample {
        let moments = self.moments();
        let keys = &moments;
        let Some(last) = keys.last() else {
            return DaylightSample::DARK;
        };
        let h = wrap_hour(hour);
        // The moments around `h`, wrapping past midnight.
        let next = keys.iter().position(|k| k.0 > h);
        let ((_, a), (_, b), span, into) = match next {
            Some(0) | None => {
                let (a, b) = (*last, keys[0]);
                let span = b.0 + 24.0 - a.0;
                let into = if h >= a.0 { h - a.0 } else { h + 24.0 - a.0 };
                (a, b, span, into)
            }
            Some(i) => {
                let (a, b) = (keys[i - 1], keys[i]);
                (a, b, b.0 - a.0, h - a.0)
            }
        };
        let t = if span > 0.0 {
            (into / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mix = |a: &DaytimeColor, b: &DaytimeColor| {
            (
                a.linear().lerp(b.linear(), t),
                a.multiplier + (b.multiplier - a.multiplier) * t,
            )
        };
        DaylightSample {
            sun: mix(&a.sun, &b.sun),
            ambient: mix(&a.ambient, &b.ambient),
            sky: mix(&a.sky, &b.sky),
        }
    }

    /// What makes the profile unreadable: both kinds or neither, keys out of order or
    /// overlapping, colours out of range.
    pub fn check(&self) -> Result<(), String> {
        let phased = self.day.is_some() && self.night.is_some();
        let keyed = !self.keys.is_empty();
        if phased == keyed || (keyed && (self.day.is_some() || self.night.is_some())) {
            return Err("give either a day and a night look or keys".into());
        }
        if let Some(problem) = self.key_problem() {
            return Err(problem);
        }
        for color in self.colors() {
            if color.rgb.iter().any(|c| !(0.0..=255.0).contains(c))
                || !(0.0..=10.0).contains(&color.multiplier)
            {
                return Err("colours are 0–255, multipliers 0–10".into());
            }
        }
        Ok(())
    }

    /// Every colour the profile holds.
    fn colors(&self) -> Vec<DaytimeColor> {
        let looks = self.day.iter().chain(&self.night);
        looks
            .flat_map(|l| [l.ambient, l.sky, l.sun])
            .chain(self.keys.iter().flat_map(|k| [k.ambient, k.sky, k.sun]))
            .collect()
    }
}

impl DaylightSample {
    const DARK: Self = Self {
        sun: (Vec3::ZERO, 0.0),
        ambient: (Vec3::ZERO, 0.0),
        sky: (Vec3::ZERO, 0.0),
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DaytimeLook {
    pub ambient: DaytimeColor,
    pub sky: DaytimeColor,
    pub sun: DaytimeColor,
}

/// A colour as 0–255 sRGB components and an intensity.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DaytimeColor {
    pub rgb: [f32; 3],
    pub multiplier: f32,
}

impl DaytimeColor {
    fn linear(&self) -> Vec3 {
        Vec3::from_array(self.rgb.map(|c| srgb_to_linear(c / 255.0)))
    }
}

/// Hours where dawn and dusk blend the palettes.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Phases {
    pub dawn_start: f32,
    pub dawn_end: f32,
    pub dusk_start: f32,
    pub dusk_end: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundProbe {
    pub up: [f32; 3],
    pub side: [f32; 3],
    pub down: [f32; 3],
}

/// Environment irradiance as order-2 spherical harmonics of radiance (y up: the sky
/// above is brightest, D121), and the strength it is applied with. It is the sky light's
/// shape: an atmosphere's ambient (tint, strength) and the hour scale it, and its
/// `environmentStrength` on top.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvironmentProbe {
    pub intensity: f32,
    pub irradiance: [[f32; 3]; 9],
}

/// The sun's shadow map: resolution, the height band around the focus the view is
/// fitted to, padding and the size step (world units).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowConfig {
    pub resolution: u32,
    pub below: f32,
    pub above: f32,
    pub padding: f32,
    pub step: f32,
}

// --- base/landscape/biomes/<id>.json ---------------------------------------------------------

/// Everything a map's world looks like: a biome (what the world is made of) under an
/// atmosphere (how it feels), composed by [`crate::look`]; in this one shape for tests.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BiomeConfig {
    pub name: String,
    /// What the biome is about, for the map editor's biome picker.
    #[serde(default)]
    pub description: Option<String>,
    /// Its picture in the picker: an icon asset (`<id>/image.png` in the pack).
    #[serde(default)]
    pub preview: Option<String>,
    /// A profile of [`LightingConfig::daylight`], or the atmosphere's own keys (D124).
    pub daylight: DaylightChoice,
    pub light: BiomeLight,
    pub canopy: Canopy,
    pub grade: Grade,
    /// Bloom of bright highlights (post).
    pub bloom: Bloom,
    /// Screen-space contact shading (post).
    pub contact: Contact,
    /// Volumetric haze and light shafts in canopy openings (post).
    pub atmosphere: Atmosphere,
    pub terrain: TerrainLayers,
    /// Catalogue water profile of wet cells without their own.
    pub water: String,
    /// Catalogue water profile of painted shallows without their own; the biome's water
    /// when absent.
    #[serde(default)]
    pub shallow_water: Option<String>,
    pub surroundings: Surroundings,
    /// Grass coverage added around foliage (and trees) when the map is compiled.
    pub ground_cover: GroundCover,
    /// Ambient dust in the light and falling leaves (motes.rs); none by default.
    #[serde(default)]
    pub motes: Option<Motes>,
    /// How a map's blocks are dressed (D80; `canopy_scene::generate`). Maps without
    /// blocks, or biomes without this, look as authored.
    #[serde(default)]
    pub blocks: Option<BlockLook>,
    /// The grass a map paints cell by cell (`terrain/grass-cover.grid`: n is `grass[n - 1]`),
    /// drawn as blades ([`crate::terrain::grass`]).
    #[serde(default)]
    pub grass: Vec<GrassKind>,
    /// The ground details a map of this biome may lay (D133): sets of flat cut-outs
    /// pressed onto the ground ([`crate::details`]), drawn in this order.
    #[serde(default)]
    pub details: Vec<DetailSet>,
    /// What the place sounds like (D97): sound event ids the game plays; the renderer
    /// only carries them.
    #[serde(default)]
    pub ambience: Option<Ambience>,
    /// Distance and height fog over the whole world (D118, [`crate::world_fog`]); none by
    /// default, the surroundings' haze alone.
    #[serde(default)]
    pub fog: Option<crate::world_fog::Fog>,
    /// The atmosphere the look was made with (`atmosphere.<name>`, [`crate::look`]).
    #[serde(default)]
    pub atmosphere_id: String,
    /// Its default weather (a map's `weather.kind`), when the map sets none.
    #[serde(default)]
    pub weather: Option<String>,
}

/// A biome's ambience loops by the hour: `day` from dawn to dusk, `night` after; one
/// alone plays all day.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ambience {
    #[serde(default)]
    pub day: Option<String>,
    #[serde(default)]
    pub night: Option<String>,
}

/// How a map's blocks look in this biome (D80, D125): every drop between levels is a
/// sheer wall from its top to its foot in the biome's wall texture, and voids fall into
/// the abyss. Nothing else is generated: the ground is the map's own paint, cell by cell
/// (`terrain/ground.grid`), and everything on it is placed by hand.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BlockLook {
    /// The walls' texture: every wall's, but where a map paints one of `walls`. Where the
    /// wall has a kit, only drops no piece fits (ramp sides, odd drops) keep the texture.
    pub cliff: Option<CliffLook>,
    /// The biome's own cliff kit: modelled rock pieces standing along every wall the map
    /// leaves to the biome (`terrain/walls.grid` 0), `cliff` where nothing fits.
    #[serde(default)]
    pub kit: Option<KitLook>,
    /// The other walls a map can paint cell by cell (`terrain/walls.grid`: n is `walls[n - 1]`),
    /// each a texture and optionally a kit of its own.
    #[serde(default)]
    pub walls: Vec<CliffLook>,
    /// What a void block falls into (the [`AbyssLook`] default when absent).
    #[serde(default)]
    pub abyss: AbyssLook,
}

/// What a map's voids fall into (a void block draws no ground): the faces of its ledges
/// drop `depth` metres to a floor, and every surface under a ledge's rim (faces, the
/// floor, bodies falling in) fades into `color` over the first `fade` metres down.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AbyssLook {
    /// What the bottom of the void is: the colour everything fades into.
    pub color: Hex,
    /// Metres under the rim over which surfaces fade into the colour (0.5–32).
    pub fade: f32,
    /// Metres from the rim down to the void's floor; at least `fade` (up to 64).
    pub depth: f32,
}

impl Default for AbyssLook {
    fn default() -> Self {
        // Night-black with a breath of blue, faces fading over 16 m to a floor 28 m down
        // (D118: the deepest of the options reviewed, chosen over pure black).
        Self {
            color: Hex([4, 5, 10]),
            fade: 16.0,
            depth: 28.0,
        }
    }
}

/// A wall's texture: one image from the wall's top to its foot, tiled along it (D125).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CliffLook {
    /// Shown in the editor's Walls tool.
    #[serde(default)]
    pub name: String,
    /// Pack texture entries.
    pub albedo: String,
    pub normal: Option<String>,
    /// Metres one texture tile covers.
    pub tile: f32,
    pub roughness: f32,
    /// How much of the biome's frost the walls take (1: all).
    #[serde(default = "one")]
    pub frost: f32,
    /// A cliff kit standing along these walls where its pieces fit (for `blocks.walls`
    /// entries; the biome's own wall takes `blocks.kit`).
    #[serde(default)]
    pub kit: Option<KitLook>,
}

/// A cliff kit (the cliff piece contract, D125): rock pieces the generator stands
/// along every wall run that takes it, bent along the run and stretched to fit, in one
/// rock material whose strata follow world height.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KitLook {
    /// Shown in the editor's Walls tool.
    #[serde(default)]
    pub name: String,
    /// A kit manifest (`landscape/kits/<id>.json`, `{"kit": id, "pieces": […]}`) whose
    /// pieces the kit takes when it lists none itself (resolved as the biome loads).
    #[serde(default)]
    pub manifest: Option<String>,
    #[serde(default)]
    pub pieces: Vec<KitPieceLook>,
    pub rock: RockLook,
}

/// What a kit piece is for: a straight stretch, a convex 90° corner (`outer`), a concave
/// one (`inner`), or a 45° turn (`diagonal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KitRole {
    Straight,
    Outer,
    Inner,
    Diagonal,
}

/// One piece of a kit, with its variants. Model space: origin on the cells' edge at the
/// wall's top, +X along the wall, +Z out over the drop, −Z the plateau. A straight piece
/// spans x 0…`length`; a corner's two arms, `length` together, meet at the origin (outer:
/// x −2…0 facing +Z, then z 0…−2 facing +X; inner: then z 0…+2 facing −X); a diagonal's
/// turn by 45° (towards −Z for an outer `turn`, +Z for an inner one).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KitPieceLook {
    pub role: KitRole,
    /// Levels it drops (3 m each): 1 or 2. Taller drops stack pieces.
    #[serde(default = "one_level")]
    pub levels: u8,
    /// Nominal length in metres (a corner's or diagonal's: both arms together).
    pub length: f32,
    /// The model asset id (a kit manifest's form), and more variants in `models` (chosen
    /// by a hash of where the piece stands, never the same twice in a row).
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
    /// Whether a straight piece may stand mirrored along the wall (its ends alike).
    #[serde(default = "yes")]
    pub mirrors: bool,
    /// A diagonal piece's turn.
    #[serde(default)]
    pub turn: Option<KitTurn>,
    /// Metres the piece's top plate reaches in behind the edge; the wall's top and the
    /// grass stop a metre short of it, so the ground's paint runs over its inner end.
    /// Absent: a lip only (the wall's top stops 1.3 m in).
    #[serde(default)]
    pub plate: Option<f32>,
}

impl KitPieceLook {
    /// Every model of the piece: `model`, then `models`.
    pub fn variants(&self) -> impl Iterator<Item = &str> {
        self.model.iter().chain(&self.models).map(String::as_str)
    }

    /// Whether a diagonal turns inward (concave).
    pub fn concave(&self) -> bool {
        self.turn == Some(KitTurn::Inner)
    }
}

/// Which way a diagonal piece turns: towards the plateau (`outer`, convex) or away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KitTurn {
    Outer,
    Inner,
}

fn yes() -> bool {
    true
}

fn one_level() -> u8 {
    1
}

/// A kit's rock: strata textures mapped by world height (bands follow world Y, so pieces
/// read as one formation) and across the wall's horizontal, triplanar; up-facing surfaces
/// near the wall's top take the ground's paint.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RockLook {
    /// Pack texture entries: albedo (sRGB, roughness in alpha) and normal.
    pub albedo: String,
    #[serde(default)]
    pub normal: Option<String>,
    /// Metres of height one texture tile covers (its strata repeat this often).
    pub band: f32,
    /// Metres one texture tile covers along the wall.
    pub tile: f32,
    pub roughness: f32,
    /// How far below the wall's top up-facing rock takes the ground's paint, metres.
    #[serde(default = "default_paint_depth")]
    pub paint_depth: f32,
    /// How much of the biome's frost the rock takes (1: all).
    #[serde(default)]
    pub frost: f32,
    /// Metres the lips sink at the most, wandering along every run, so no top line is
    /// level.
    #[serde(default = "default_lip_sink")]
    pub lip_sink: f32,
    /// Metres the lips bite back from the edge at the most (never out over the drop), so
    /// no top line runs straight.
    #[serde(default = "default_lip_bite")]
    pub lip_bite: f32,
    /// The colour its up-facing rock takes over the rock's own, its cracks and light kept
    /// (a lighter "top" layer, D144); from the kit manifest's `top` unless the biome sets
    /// one. None: a little lighter than the rock.
    #[serde(default)]
    pub top: Option<RockTop>,
    /// A grade of its own colour (its faces, and what the top colour leaves), from the kit
    /// manifest's `face` unless the biome sets one. None: as the pieces are.
    #[serde(default)]
    pub face: Option<RockFace>,
}

/// A kit rock's grade.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RockFace {
    /// Brightness factor.
    #[serde(default = "one")]
    pub gain: f32,
    /// Saturation factor (0 grey, 1 as it is).
    #[serde(default = "one")]
    pub saturation: f32,
}

/// A kit rock's top colour.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RockTop {
    pub tint: Hex,
    /// How much of the top colour up-facing rock takes (0–1).
    #[serde(default = "one")]
    pub strength: f32,
}

fn default_lip_bite() -> f32 {
    0.55
}

fn default_lip_sink() -> f32 {
    0.45
}

fn default_paint_depth() -> f32 {
    0.8
}

/// A set of ground details (D133, `landscape/details/<id>.json`): flat cut-outs of one
/// atlas a map presses onto its ground, stones, pebbles, stains, cracks, fallen leaves.
/// Shown only: nothing in the simulation reads them.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DetailSet {
    /// What a map's details name; a set file's is its file name.
    pub id: String,
    /// Shown in the editor's Detail tool.
    pub name: String,
    /// Pack texture entry: the cut-outs' colour with their coverage in alpha (straight, the
    /// colour bled past the edge; a soft dark rim outside a piece is the shade where it
    /// meets the ground), `cells` × `cells` squares.
    pub albedo: String,
    /// Pack texture entry over the same squares: the surface's lean in red and green (a
    /// normal map's x and y, along the image's right and down) and its height in blue.
    /// Without it the pieces lie flat.
    #[serde(default)]
    pub relief: Option<String>,
    /// Squares along the atlas's side.
    pub cells: u32,
    /// The pieces, in the order they are drawn: a group named earlier lies under the
    /// groups named after it (stains under pebbles under stones).
    pub pieces: Vec<DetailPiece>,
    /// Its pieces are bases' decals (D167): pads drawn under hall spots; the editor gives
    /// a new base the first piece of the biome's first such set.
    #[serde(default)]
    pub bases: bool,
}

/// One piece of a [`DetailSet`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DetailPiece {
    /// What a map's details name, unique in the set.
    pub name: String,
    /// What it is ("Stones", "Pebbles"): the Detail tool lays a group's pieces mixed, and
    /// the groups are the set's layers.
    pub group: String,
    /// Its first square in the atlas, column and row.
    pub cell: [u32; 2],
    /// Squares it covers across and down.
    #[serde(default = "detail_span")]
    pub span: [u32; 2],
    /// How wide it lies, metres: the smallest and largest the Detail tool lays.
    pub size: [f32; 2],
    /// How high its relief's white stands above the ground for each metre of its width:
    /// what its shadow is cast from. Zero lies flat and casts none (stains).
    #[serde(default)]
    pub relief: f32,
}

fn detail_span() -> [u32; 2] {
    [1, 1]
}

impl DetailSet {
    /// The piece `name`, with its place in [`Self::pieces`].
    pub fn piece(&self, name: &str) -> Option<(usize, &DetailPiece)> {
        self.pieces.iter().enumerate().find(|(_, p)| p.name == name)
    }

    /// The groups in the order they are drawn (each where its first piece stands).
    pub fn groups(&self) -> Vec<&str> {
        let mut groups: Vec<&str> = Vec::new();
        for piece in &self.pieces {
            if !groups.contains(&piece.group.as_str()) {
                groups.push(&piece.group);
            }
        }
        groups
    }
}

/// Most detail sets a biome may offer, and most pieces in one.
pub const DETAIL_MAX_SETS: usize = 8;
pub const DETAIL_MAX_PIECES: usize = 256;

/// A kind of grass: blades rooted in the ground's colour, turning to their own towards the
/// tip, leaning and swaying in the wind.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrassKind {
    /// Shown in the editor's Grass tool.
    pub name: String,
    /// A blade's height, metres: from the first to the second, at random.
    pub height: [f32; 2],
    /// A blade's width at its root, metres.
    pub width: f32,
    /// Blades per square metre (at most [`GRASS_MAX_DENSITY`]).
    pub density: f32,
    /// The blade's own colour above its root, and at its tip.
    pub color: Hex,
    pub tip: Hex,
    /// Share of the blade's height over which it turns from the ground's colour to its own.
    #[serde(default = "grass_root")]
    pub root: f32,
    /// Random brightness from blade to blade (0–1).
    #[serde(default = "grass_variation")]
    pub variation: f32,
    /// How far blades lean from upright (0 upright, 1 lying almost flat).
    pub lean: f32,
    /// How much the wind sways them (0 still, 1 strongly).
    pub wind: f32,
    /// How much blades gather into tufts (0 evenly spread, 1 tight tufts).
    #[serde(default)]
    pub clump: f32,
    /// Another kind growing among these: its number (from 1) and its share of the blades.
    #[serde(default)]
    pub mix: Option<GrassMix>,
}

/// Another kind of grass mixed into one.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GrassMix {
    /// Its number in the biome's `grass` (from 1).
    pub kind: u8,
    /// Its share of the blades (0–1).
    pub share: f32,
}

/// Most blades per square metre a grass kind may have.
pub const GRASS_MAX_DENSITY: f32 = 160.0;
/// Most grass kinds a biome may have (`terrain/grass-cover.grid` keeps 4 bits a cell).
pub const GRASS_MAX_KINDS: usize = 15;

fn grass_root() -> f32 {
    0.3
}

fn grass_variation() -> f32 {
    0.15
}

/// A biome's ambient motes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Motes {
    /// Dust motes glinting where light falls through the canopy (close cameras).
    pub dust: u32,
    /// Brightness of the dust in the light.
    pub dust_brightness: f32,
    /// Leaves drifting down around the view.
    pub leaves: u32,
    /// Pack texture of one falling leaf, alpha-masked (needed with leaves).
    pub leaf_texture: Option<String>,
    /// Leaf size in metres.
    pub leaf_size: f32,
    /// Snowflakes falling round the view (a map's snow).
    #[serde(default)]
    pub snow: u32,
    /// Raindrops streaking down round the view (a map's rain).
    #[serde(default)]
    pub rain: u32,
    /// Fireflies drifting low over the ground round the view (an enchanted forest).
    #[serde(default)]
    pub fireflies: u32,
}

/// A map's weather (`landscape.environment.weather`): it adds to the biome's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Weather {
    #[default]
    Clear,
    Rain,
    Snow,
    /// Sunlight in shafts through a light haze.
    GodRays,
    /// An enchanted evening: the light a little softer and cast towards violet-blue, with
    /// fireflies; light-handed, so play stays clear (D92).
    EnchantedForest,
}

impl Weather {
    /// The light under this weather: rain dims and cools it, snow softens it and frosts
    /// the ground, god rays brighten the sun a little.
    pub fn light(self, lighting: &mut Lighting) {
        match self {
            Weather::Clear => {}
            Weather::Rain => {
                lighting.sun *= 0.45;
                lighting.sun_intensity *= 0.45;
                lighting.ambient *= Vec3::new(0.82, 0.86, 0.94);
                lighting.sky *= Vec3::new(0.85, 0.9, 1.0);
                lighting.shadow_softness *= 1.8;
            }
            Weather::Snow => {
                lighting.sun *= 0.72;
                lighting.sun_intensity *= 0.72;
                lighting.ambient *= 1.08;
                lighting.shadow_softness *= 1.4;
                lighting.frost = (lighting.frost + 0.3).min(1.0);
            }
            Weather::GodRays => {
                lighting.sun *= 1.12;
                lighting.sun_intensity *= 1.12;
            }
            Weather::EnchantedForest => {
                // A warm golden key that holds its strength into the evening (low, so it
                // rakes and throws long shadows) against a cool violet-blue fill.
                let gold = Vec3::new(1.0, 0.6, 0.28);
                let intensity = lighting.sun_intensity.max(ENCHANTED_SUN) * 0.85;
                lighting.sun_color = gold;
                lighting.sun_intensity = intensity;
                lighting.sun = gold * intensity;
                // High enough to reach into clearings between the giants: its own azimuth,
                // at least ENCHANTED_ELEVATION up.
                let d = lighting.sun_direction;
                let flat = Vec3::new(d.x, 0.0, d.z).normalize_or(Vec3::X);
                let up = d.y.max(ENCHANTED_ELEVATION.sin());
                lighting.sun_direction = (flat * (1.0 - up * up).sqrt() + Vec3::Y * up).normalize();
                // The fill stays violet rather than the clear night's blue, and the crowns
                // shade it too: deep pools between the beams, where the fireflies glow.
                lighting.ambient *= Vec3::new(1.06, 0.84, 0.61);
                lighting.sky *= Vec3::new(1.15, 0.92, 0.72);
                lighting.canopy.sky_shade = 1.0;
            }
        }
    }
}

/// The least sun an enchanted forest keeps (before its share), so its evening stays golden,
/// and the least elevation it keeps (radians), so it still reaches the ground.
const ENCHANTED_SUN: f32 = 5.6;
const ENCHANTED_ELEVATION: f32 = 0.58;

impl Weather {
    /// The finish under this weather, when it has its own: an enchanted forest is richer
    /// and more saturated, its edges darker.
    pub fn grade(self, grade: &mut Grade) -> bool {
        match self {
            Weather::EnchantedForest => {
                grade.contrast = (grade.contrast * 1.06).min(2.0);
                grade.saturation = (grade.saturation * 1.14).min(2.0);
                grade.vignette = grade.vignette.max(0.36);
                true
            }
            _ => false,
        }
    }
}

/// How the light is toned through the day (`lighting.json`'s `toning`): multipliers of
/// the sun, ambient and sky colours at dawn, at dusk and by night.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Toning {
    pub dawn: Tone,
    pub dusk: Tone,
    pub night: Tone,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tone {
    pub sun: [f32; 3],
    pub ambient: [f32; 3],
    pub sky: [f32; 3],
}

/// The weights of dawn, dusk and night at `hour`: dawn and dusk swell over an hour and a
/// half either side of 6:30 and 18:00; night holds from 19:30 to 5:00.
pub fn tone_weights(hour: f32) -> (f32, f32, f32) {
    let h = wrap_hour(hour);
    let bump = |centre: f32, width: f32| {
        let t = (1.0 - (h - centre).abs() / width).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let day = smoothstep(5.0, 7.0, h) * (1.0 - smoothstep(17.5, 19.5, h));
    (bump(6.5, 1.5), bump(18.0, 1.5), 1.0 - day)
}

/// Unreal's lighting terms (under trial, docs/renderer.md, the Unreal lighting model, D182): one directional light,
/// one sky light, a fixed exposure; their units as Unreal takes them (lux for the sun,
/// radiance for the sky), colours linear.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnrealLight {
    /// Unit vector towards the sun, in the world's frame.
    pub sun_direction: [f32; 3],
    /// The sun's linear colour (its light colour times its temperature's).
    pub sun_color: [f32; 3],
    /// The sun's illuminance (Unreal's directional `Intensity`, lux).
    pub sun_intensity: f32,
    /// The sky light's linear radiance (its upper hemisphere, as an upward face sees it).
    pub sky_color: [f32; 3],
    pub sky_intensity: f32,
    /// The lower hemisphere's linear radiance (Unreal's `LowerHemisphereColor`).
    #[serde(default)]
    pub lower_color: [f32; 3],
    /// The sky light's radiance as 9 spherical-harmonic coefficients in the world's frame
    /// (lighting.wgsl `environment_irradiance`), before `sky_intensity`; without them the
    /// sky is the upper colour over the lower.
    #[serde(default)]
    pub sky_sh: Option<[[f32; 3]; 9]>,
    /// Scene-referred light times this before the tone curve (Unreal's exposure).
    pub exposure: f32,
    /// The average brightness Unreal's reflection environment normalises reflections by (its
    /// reflection captures' and sky light's, composited): reflections are scaled by a
    /// surface's indirect irradiance over this, so they dim where little light arrives.
    /// None: reflections as they are.
    #[serde(default)]
    pub reflection_average: Option<f32>,
    /// Unreal's screen-space ambient occlusion with its post-process settings; none without.
    #[serde(default)]
    pub ambient_occlusion: Option<crate::occlusion::Settings>,
    /// The stationary sun's dynamic shadow distance, metres (Unreal's
    /// `DynamicShadowDistanceStationaryLight`): inside it every surface takes the live shadow
    /// map, as Unreal's cascades shade the whole scene there; beyond it lightmapped surfaces
    /// take their baked shadow, faded in over the last tenth. None: baked shadows wherever a
    /// surface has one.
    #[serde(default)]
    pub dynamic_shadow_distance: Option<f32>,
    /// How ground out of sight is shown, in place of the game's own fog of war look.
    #[serde(default)]
    pub fog_of_war: Option<FogOfWarLook>,
    /// The sun's live shadows as Unreal's cascades, out to `dynamic_shadow_distance`.
    #[serde(default)]
    pub shadow_cascades: Option<UnrealCascades>,
    /// What follows the tone mapper: Unreal's FXAA, then a luma sharpen.
    #[serde(default)]
    pub finish: Option<FinishLook>,
}

/// Unreal's cascaded shadow maps for its directional light ([`crate::shadow::cascades`]): two
/// cascades, the split at 1 / (1 + `exponent`) of the dynamic shadow distance.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnrealCascades {
    /// Texels across each cascade's map.
    pub resolution: u32,
    /// Unreal's `CascadeDistributionExponent`.
    pub exponent: f32,
    /// The share of the near cascade's length it crosses into the far one over.
    pub transition: f32,
}

/// The passes after the tone mapper under the Unreal model (`shaders/finish.wgsl`): Unreal's
/// FXAA on the display colour, then a luma sharpen.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FinishLook {
    pub sharpen_intensity: f32,
    pub sharpen_clamp: f32,
    pub sharpen_relaxation: f32,
    /// Centimetres of depth between neighbours at which the sharpening is still whole.
    pub sharpen_depth_threshold: f32,
}

/// The Unreal model's fog of war (a post-process material before the tone mapper): out of sight
/// the scene's light becomes saturate(0.8 x light + 0.1) x `color`, a quarter desaturated.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FogOfWarLook {
    pub color: [f32; 3],
    /// Metres between the 16 rings the sight's edge is blurred over.
    pub ring: f32,
    /// Metres one repeat of the edge's drifting noise covers.
    pub noise_tile: f32,
    /// The fog's strength multiplier and sum: the scene's own share
    /// is saturate(multiplier x the display-encoded sight + sum).
    pub strength_multiplier: f32,
    pub strength_sum: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BiomeLight {
    pub sun_tint: Hex,
    pub sun_strength: f32,
    /// Degrees the clock orbit is turned about +y.
    pub sun_direction: f32,
    /// Elevation scale: the orbit's elevation × `sun_height / 60`.
    pub sun_height: f32,
    pub ambient_tint: Hex,
    pub ambient_strength: f32,
    pub sky_tint: Hex,
    pub fill_strength: f32,
    /// Shadow filter radius in shadow-map texels.
    pub shadow_softness: f32,
    /// The sun's apparent width in degrees: a shadow's edge is `shadow_softness` wide
    /// where it touches its caster and widens with the distance to it (the real sun is
    /// half a degree; a stylised afternoon takes several). 0: one width everywhere.
    #[serde(default)]
    pub shadow_spread: f32,
    /// How dark the terrain's canyons are (D135): the ambient and sky light of ground,
    /// scenery and units falls to `canyon_shade_tint` where walls, banks and hills hide
    /// the sky ([`crate::terrain::sky`]), by `1 − exp(−(strength × hidden share)²)`: a
    /// long wall's foot hides half the sky, ground as far from it as it is high a
    /// seventh. The sun's light and its shadows stay as they are. 0: none.
    #[serde(default)]
    pub canyon_shade: f32,
    /// What the ambient light turns into where no sky is seen: its brightness times this
    /// colour, its own colour lost (black when absent).
    #[serde(default)]
    pub canyon_shade_tint: Option<Hex>,
    /// Rime on the scenery (0 none, 1 white): upward faces of props, trees and generated
    /// cliffs turn frosty; units and buildings never do (D80).
    #[serde(default)]
    pub frost: f32,
    /// Metres over its base above which a giant (scenery with the `canopy` capability)
    /// casts no shadow (D64): its crown or cap above stays in view but leaves the playable
    /// ground in the map's own light; its stalk or bole below keeps its long shadow.
    #[serde(default = "shadow_ceiling")]
    pub shadow_ceiling: f32,
    /// The Unreal lighting model (docs/renderer.md, the Unreal lighting model, D182), under trial: when set, it alone
    /// lights the frame, with Unreal's terms and values: the sun, the sky light, the
    /// exposure and the filmic tone curve. Everything else in `light` is ignored.
    #[serde(default)]
    pub unreal: Option<UnrealLight>,
    /// A light of their own on live models (units and buildings), as Warcraft III's
    /// unit light rig: they take its key and fill instead of the sun, ambient, sky and
    /// environment, so an army stays readable in a dark place (D121). Absent: they are
    /// lit as everything else.
    #[serde(default)]
    pub units: Option<UnitLight>,
    /// How much of the environment's light reaches surfaces: its sky irradiance and
    /// reflections (`config/lighting.json`), which follow the ambient's tint and strength
    /// and the hour (D121). 1 when absent.
    #[serde(default = "full_environment")]
    pub environment_strength: f32,
}

fn shadow_ceiling() -> f32 {
    75.0
}

fn full_environment() -> f32 {
    1.0
}

/// The light on live models alone ([`BiomeLight::units`], D121): a key and a fill
/// described like the atmosphere's sun and ambient (tints over the daylight palette's
/// sun and ambient, and strengths), so they change over the hours as the main light
/// does. It replaces the main light on units and buildings only: the terrain, scenery
/// and water keep the atmosphere's; scenery, spell and effect lights reach units as
/// before. (It folds in D83's night rim and fill, which no atmosphere used any more.)
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnitLight {
    /// The key's colour over the palette's sun, and its strength (as `sunStrength`).
    pub key_tint: Hex,
    pub key_strength: f32,
    /// Where the key comes from, as `sunDirection` and `sunHeight`; the sun's own when
    /// both are absent, and then the key takes the sun's shadows and canopy shade too.
    #[serde(default)]
    pub key_direction: Option<f32>,
    #[serde(default)]
    pub key_height: Option<f32>,
    /// The fill's colour over the palette's ambient, and its strength (as
    /// `ambientStrength`): flat, from every side, no shadow takes it away.
    pub fill_tint: Hex,
    pub fill_strength: f32,
    /// Whether the key and fill follow the hour (true when absent); false holds them at
    /// noon's colour, strength and direction whatever the hour.
    #[serde(default)]
    pub follows_daylight: Option<bool>,
}

/// The unit light resolved for an hour ([`UnitLight`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitLighting {
    /// Linear irradiance of the key, and the unit vector towards it.
    pub key: Vec3,
    pub direction: Vec3,
    /// The key is the sun: it takes the sun's shadow map and the canopy's shade.
    pub follows_sun: bool,
    /// Linear irradiance of the fill.
    pub fill: Vec3,
}

fn full_shade() -> f32 {
    1.0
}

/// The dappled light of the overhead forest.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Canopy {
    pub height: f32,
    pub scale: f32,
    pub coverage: f32,
    pub softness: f32,
    pub strength: f32,
    /// Share of the shade that falls on the sky's light as well as the sun's (1 darkens
    /// everything under the crowns alike; lower keeps the shade lit by the cool sky).
    #[serde(default = "full_shade")]
    pub sky_shade: f32,
    pub sway: f32,
    pub speed: f32,
    /// Moving cloud shadow: the sun dimmed by up to this share over time (0 when
    /// absent). Disabled (D121): contributes almost nothing in our looks; kept so it need not be rebuilt; do not use without a reason.
    /// (Measured at 0.04 on Underleaf: under 0.8 levels on average and no pixel past 4.)
    #[serde(default)]
    pub cloud_shadow: f32,
    pub seed: u32,
}

/// The biome finish, in display (sRGB-encoded) space.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Grade {
    pub exposure: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// Knee of the hue-preserving highlight shoulder; 0 bypasses it (values clip at 1).
    pub highlight_shoulder: f32,
    /// Split toning: shadows towards `shadow_tint`, highlights towards `highlight_tint`, by
    /// `split_strength`. Disabled (D121, Jiri 2026-11-08: "drop toning"): every shipped
    /// atmosphere sets 0, for crisper, neutral darks; kept so it need not be rebuilt; do not
    /// use without a reason.
    pub shadow_tint: Hex,
    pub highlight_tint: Hex,
    pub split_strength: f32,
    pub vignette: f32,
    /// A 16³ look-up table blended over the identity (content `GradeLut`): under the Unreal
    /// model on the tone curve's log-encoded input, as Unreal's `ColorGradingLUT`.
    #[serde(default)]
    pub lut: Option<GradeLut>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GradeLut {
    pub intensity: f32,
    /// 4096 `rrggbb` entries, red fastest.
    pub rgb: String,
}

impl GradeLut {
    const SIZE: usize = 16;

    /// The table at `c` (0–1 each), trilinear.
    fn sample(&self, c: Vec3) -> Vec3 {
        let n = Self::SIZE;
        let bytes = self.rgb.as_bytes();
        let at = |r: usize, g: usize, b: usize| {
            let i = ((b * n + g) * n + r) * 6;
            let ch = |k: usize| {
                std::str::from_utf8(bytes.get(i + k..i + k + 2).unwrap_or(b"00"))
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                    .unwrap_or(0) as f32
                    / 255.0
            };
            Vec3::new(ch(0), ch(2), ch(4))
        };
        let p = c.clamp(Vec3::ZERO, Vec3::ONE) * (n - 1) as f32;
        let i = p.floor().min(Vec3::splat((n - 2) as f32));
        let f = p - i;
        let (r, g, b) = (i.x as usize, i.y as usize, i.z as usize);
        let mut out = Vec3::ZERO;
        for (db, wb) in [(0, 1.0 - f.z), (1, f.z)] {
            for (dg, wg) in [(0, 1.0 - f.y), (1, f.y)] {
                for (dr, wr) in [(0, 1.0 - f.x), (1, f.x)] {
                    out += at(r + dr, g + dg, b + db) * (wr * wg * wb);
                }
            }
        }
        out
    }
}

/// Bloom of highlights over `threshold` (linear light). Disabled (D121): contributes almost nothing in our looks; kept so it need not be rebuilt; do not use without a reason.
/// (Measured: under 0.2 levels on every view, spells by day and night included; our
/// glows are painted into the effects' textures.) An atmosphere without `bloom` has none.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bloom {
    pub strength: f32,
    pub threshold: f32,
    pub knee: f32,
    pub radius: f32,
}

impl Bloom {
    /// No bloom (the default, D121).
    pub const OFF: Self = Self {
        strength: 0.0,
        threshold: 1.0,
        knee: 0.1,
        radius: 1.0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub strength: f32,
    pub radius: f32,
    pub bias: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Atmosphere {
    pub enabled: bool,
    pub color: Hex,
    pub sun_tint: Option<Hex>,
    pub density: f32,
    pub shaft_density: f32,
    pub base_height: f32,
    pub height_falloff: f32,
    pub sun_strength: f32,
    pub noise_scale: f32,
    pub noise_strength: f32,
    pub drift_speed: f32,
    /// Share of the haze and shafts kept at RTS pitches (1 by default): a forest can keep
    /// its beams for close cameras, where they are the scene, and leave the army clear.
    #[serde(default = "one")]
    pub overhead_strength: f32,
    /// Elevation of the light shafts in degrees, when they fall from the canopy's gaps more
    /// steeply than the sun (light from above under a low sun); they then follow the gaps
    /// alone, not the sun's shadows. `None`: along the sun.
    #[serde(default)]
    pub shaft_elevation: Option<f32>,
    /// Drift of the mist noise (x, z); the old game's calm-weather wind by default.
    #[serde(default = "calm_wind")]
    pub wind: [f32; 2],
}

fn one() -> f32 {
    1.0
}

fn calm_wind() -> [f32; 2] {
    [0.4, 0.2]
}

/// The old game's warm shaft tint when a biome names none.
pub const DEFAULT_SHAFT_TINT: Hex = Hex([0xff, 0xe3, 0xb8]);

/// Most extra ground layers a biome may carry (`terrain.extra`). With the six built-in
/// ones and the map's painted walls they stay under the renderer's
/// [`crate::terrain::MAX_LAYERS`]; only the layers a map paints upload their textures.
pub const MAX_EXTRA_GROUNDS: usize = 32;

/// The six built-in ground layers. Which grid drives each is the renderer's rule (old
/// `authoredTerrain`): soil is the base, grass follows the grass coverage, dirt and stones
/// paint channels, waterbed the water depth and rock the rock coverage and slope.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainLayers {
    pub soil: GroundLayer,
    pub grass: GroundLayer,
    pub dirt: GroundLayer,
    pub waterbed: GroundLayer,
    pub stones: GroundLayer,
    pub rock: GroundLayer,
    /// More tiled grounds after the six, fed only by paint (a block recipe's patches):
    /// paint of a material one of them names goes to it.
    #[serde(default)]
    pub extra: Vec<GroundLayer>,
}

impl TerrainLayers {
    /// In layer order: the six built-in layers, then the extra ones.
    pub fn ordered(&self) -> Vec<&GroundLayer> {
        [
            &self.soil,
            &self.grass,
            &self.dirt,
            &self.waterbed,
            &self.stones,
            &self.rock,
        ]
        .into_iter()
        .chain(&self.extra)
        .collect()
    }
}

fn white() -> Hex {
    Hex([255; 3])
}

/// A tiled ground texture pair and how it blends.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroundLayer {
    /// Terrain-material asset whose `data.bin` is albedo + roughness.
    pub albedo: String,
    /// Terrain-material asset whose `data.bin` is normal + height.
    pub normal: String,
    /// Texture repeats per 12.5 world units (UV = world · tiling · 0.08).
    pub tiling: f32,
    /// Height-blend sharpness; negative values blend by weight alone.
    pub blend: f32,
    /// Darkens the layer towards its fringe, 0–1.
    #[serde(default)]
    pub edge: f32,
    /// How far the painted edge wanders, 0–1: at 1 the line between painted cells
    /// meanders and frays by up to about a cell (world-space noise, `edge_warp` in
    /// `terrain.wgsl`), so cell paint never reads as a staircase; 0 keeps it on the cells.
    #[serde(default)]
    pub breakup: f32,
    /// How far the paint fades out past the cells painted with it, in metres (D125's
    /// soft edges): the layer's weight falls off with distance from its cells, its width
    /// wandering with large world noise; below about 40 % weight the layer (its whole
    /// texture) mixes in linearly, above it the height blend takes over. 0 keeps the paint
    /// to its cells.
    #[serde(default)]
    pub fade: f32,
    #[serde(default = "white")]
    pub tint: Hex,
    /// Painted edges (Warcraft III's corner tiles): where the layer meets the ground under
    /// it, its outline comes from an edge sheet, one tile for each way its paint can cover
    /// a block's corners, raised into a lip the sun lights, with a shadow on the ground
    /// beside it. None: the soft blend.
    #[serde(default)]
    pub edges: Option<GroundEdges>,
}

/// A ground layer's painted edges.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroundEdges {
    /// Terrain-material asset whose `data.bin` holds the 16 corner tiles, four by four,
    /// tile `m` for the corner mask `m` (NW 1, NE 2, SW 4, SE 8), its coverage in alpha.
    pub sheet: String,
    /// How high the lip stands, in metres.
    #[serde(default = "edge_height")]
    pub height: f32,
    /// How dark its shadow on the ground beside it is, 0–1.
    #[serde(default = "edge_shadow")]
    pub shadow: f32,
}

fn edge_height() -> f32 {
    0.3
}

fn edge_shadow() -> f32 {
    0.6
}

/// Render-only ground and forest beyond the map's halo.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Surroundings {
    pub floor_texture: String,
    pub floor_color: Hex,
    pub haze_color: Hex,
    pub haze_start: f32,
    pub haze_end: f32,
    /// Giant trunks, limbs and leaves around the map (old `ForestSurroundings`).
    pub forest: Option<ForestConfig>,
}

/// The forest around the map: scenery ids of its models, the bark of the generated
/// limbs (a texture asset), the trunk rings and the overhead leaves.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ForestConfig {
    pub trunk: String,
    pub mushroom: Option<String>,
    pub log: Option<String>,
    pub limb_texture: Option<String>,
    pub rings: Vec<TrunkRingConfig>,
    pub leaf_colors: Vec<Hex>,
    pub leaf_spacing: f32,
    pub leaf_length: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrunkRingConfig {
    /// World units beyond the map border.
    pub distance: f32,
    /// World units between trunks along the ring (at most 32 per side).
    pub spacing: f32,
    pub height: f32,
}

/// Old `groundCover`: foliage within `radius` (× its scale) adds grass coverage up to
/// `strength`; trees always reach [`TREE_COVER_RADIUS`].
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundCover {
    pub radius: f32,
    pub strength: f32,
}

pub(crate) fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, ConfigError> {
    let file = path.display().to_string();
    let error = |message: String| ConfigError {
        file: file.clone(),
        message,
    };
    let bytes = std::fs::read(path).map_err(|e| error(e.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|e| error(e.to_string()))
}

impl LightingConfig {
    /// Reads and checks `config/lighting.json` under the data folder.
    pub fn load(data: &Path) -> Result<Self, ConfigError> {
        let path = data.join(CONFIG_FOLDER).join(LIGHTING_FILE);
        let config: Self = read(&path)?;
        config.validate().map_err(|message| ConfigError {
            file: path.display().to_string(),
            message,
        })?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), String> {
        let p = &self.phases;
        if !(0.0 <= p.dawn_start
            && p.dawn_start < p.dawn_end
            && p.dawn_end < p.dusk_start
            && p.dusk_start < p.dusk_end
            && p.dusk_end <= 24.0)
        {
            return Err("phases must be increasing hours within 0–24".into());
        }
        for (name, set) in &self.daylight {
            set.check().map_err(|e| format!("daylight {name}: {e}"))?;
        }
        let s = &self.shadow;
        if !s.resolution.is_power_of_two() || !(256..=4096).contains(&s.resolution) {
            return Err("shadow resolution must be a power of two in 256–4096".into());
        }
        if s.step <= 0.0 || s.padding < 0.0 || s.below < 0.0 || s.above < 0.0 {
            return Err("shadow fitting distances must be positive".into());
        }
        if !(0.0..=4.0).contains(&self.environment.intensity) {
            return Err("environment intensity must be 0–4".into());
        }
        Ok(())
    }
}

impl BiomeConfig {
    /// Reads and checks `base/landscape/biomes/<biome>.json` under the data folder under
    /// its default atmosphere (`base/landscape/atmospheres/`); [`crate::look`] for maps
    /// of other packages, chosen atmospheres and a map's overrides.
    pub fn load(data: &Path, biome: &str, lighting: &LightingConfig) -> Result<Self, ConfigError> {
        let sources = crate::look::Sources::base(data);
        crate::look::load(&sources, biome, None, None, lighting)
    }

    /// The old editor's ranges, and references to the lighting configuration.
    pub fn validate(&self, lighting: &LightingConfig) -> Result<(), String> {
        let range = |name: &str, value: f32, min: f32, max: f32| {
            if value.is_finite() && (min..=max).contains(&value) {
                Ok(())
            } else {
                Err(format!("{name} must be within {min}–{max}, got {value}"))
            }
        };
        match &self.daylight {
            DaylightChoice::Profile(name) if !lighting.daylight.contains_key(name) => {
                return Err(format!("unknown daylight profile {name}"));
            }
            DaylightChoice::Own(own) => own.check().map_err(|e| format!("daylight: {e}"))?,
            DaylightChoice::Profile(_) => {}
        }
        let l = &self.light;
        range("light.sunStrength", l.sun_strength, 0.0, 3.0)?;
        range("light.sunDirection", l.sun_direction, -180.0, 180.0)?;
        range("light.sunHeight", l.sun_height, 15.0, 85.0)?;
        range("light.ambientStrength", l.ambient_strength, 0.0, 3.0)?;
        range("light.fillStrength", l.fill_strength, 0.0, 3.0)?;
        range("light.shadowSoftness", l.shadow_softness, 0.0, 8.0)?;
        range("light.shadowSpread", l.shadow_spread, 0.0, 12.0)?;
        range("light.canyonShade", l.canyon_shade, 0.0, 32.0)?;
        range("light.shadowCeiling", l.shadow_ceiling, 5.0, 500.0)?;
        range(
            "light.environmentStrength",
            l.environment_strength,
            0.0,
            4.0,
        )?;
        if let Some(u) = &l.units {
            range("light.units.keyStrength", u.key_strength, 0.0, 6.0)?;
            range("light.units.fillStrength", u.fill_strength, 0.0, 6.0)?;
            if let Some(d) = u.key_direction {
                range("light.units.keyDirection", d, -180.0, 180.0)?;
            }
            if let Some(h) = u.key_height {
                range("light.units.keyHeight", h, 15.0, 85.0)?;
            }
        }
        let c = &self.canopy;
        range("canopy.height", c.height, 12.0, 256.0)?;
        range("canopy.scale", c.scale, 16.0, 1024.0)?;
        range("canopy.softness", c.softness, 0.01, 0.45)?;
        range("canopy.strength", c.strength, 0.0, 1.0)?;
        range("canopy.skyShade", c.sky_shade, 0.0, 1.0)?;
        range("canopy.coverage", c.coverage, 0.1, 0.95)?;
        range("canopy.sway", c.sway, 0.0, 3.0)?;
        range("canopy.speed", c.speed, 0.0, 2.0)?;
        range("canopy.cloudShadow", c.cloud_shadow, 0.0, 1.0)?;
        let g = &self.grade;
        range("grade.exposure", g.exposure, 0.25, 4.0)?;
        range("grade.contrast", g.contrast, 0.5, 2.0)?;
        range("grade.saturation", g.saturation, 0.0, 2.0)?;
        range("grade.highlightShoulder", g.highlight_shoulder, 0.0, 0.99)?;
        range("grade.splitStrength", g.split_strength, 0.0, 1.0)?;
        range("grade.vignette", g.vignette, 0.0, 1.0)?;
        if self.terrain.extra.len() > MAX_EXTRA_GROUNDS {
            return Err(format!(
                "terrain.extra takes at most {MAX_EXTRA_GROUNDS} layers"
            ));
        }
        let names = ["soil", "grass", "dirt", "waterbed", "stones", "rock"]
            .iter()
            .map(|n| n.to_string())
            .chain((0..self.terrain.extra.len()).map(|k| format!("extra[{k}]")));
        for (name, layer) in names.zip(self.terrain.ordered()) {
            range(&format!("terrain.{name}.tiling"), layer.tiling, 0.001, 16.0)?;
            range(&format!("terrain.{name}.blend"), layer.blend, -4.0, 4.0)?;
            range(&format!("terrain.{name}.edge"), layer.edge, 0.0, 1.0)?;
            range(&format!("terrain.{name}.breakup"), layer.breakup, 0.0, 1.0)?;
            range(&format!("terrain.{name}.fade"), layer.fade, 0.0, 8.0)?;
            if layer.albedo.is_empty() || layer.normal.is_empty() {
                return Err(format!("terrain.{name} needs albedo and normal assets"));
            }
        }
        let s = &self.surroundings;
        if !(s.haze_start >= 0.0 && s.haze_end > s.haze_start) {
            return Err("surroundings haze must end after it starts".into());
        }
        if let Some(f) = &s.forest {
            if f.trunk.is_empty() || f.rings.is_empty() || f.rings.len() > 8 {
                return Err("surroundings.forest needs a trunk and 1–8 rings".into());
            }
            if f.leaf_colors.is_empty() {
                return Err("surroundings.forest needs leaf colours".into());
            }
            for (i, r) in f.rings.iter().enumerate() {
                range(
                    &format!("surroundings.forest.rings.{i}.distance"),
                    r.distance,
                    0.0,
                    1024.0,
                )?;
                range(
                    &format!("surroundings.forest.rings.{i}.spacing"),
                    r.spacing,
                    8.0,
                    1024.0,
                )?;
                range(
                    &format!("surroundings.forest.rings.{i}.height"),
                    r.height,
                    1.0,
                    512.0,
                )?;
            }
            range(
                "surroundings.forest.leafSpacing",
                f.leaf_spacing,
                1.0,
                256.0,
            )?;
            range("surroundings.forest.leafLength", f.leaf_length, 0.5, 128.0)?;
        }
        if let Some(blocks) = &self.blocks {
            let a = &blocks.abyss;
            range("blocks.abyss.fade", a.fade, 0.5, 32.0)?;
            range("blocks.abyss.depth", a.depth, a.fade, 64.0)?;
        }
        if self.grass.len() > GRASS_MAX_KINDS {
            return Err(format!("grass takes at most {GRASS_MAX_KINDS} kinds"));
        }
        for (i, g) in self.grass.iter().enumerate() {
            let name = |field: &str| format!("grass.{i}.{field}");
            range(&name("height"), g.height[0], 0.01, 4.0)?;
            range(&name("height"), g.height[1], g.height[0], 4.0)?;
            range(&name("width"), g.width, 0.002, 0.5)?;
            range(&name("density"), g.density, 0.0, GRASS_MAX_DENSITY)?;
            range(&name("root"), g.root, 0.0, 1.0)?;
            range(&name("variation"), g.variation, 0.0, 1.0)?;
            range(&name("lean"), g.lean, 0.0, 1.0)?;
            range(&name("wind"), g.wind, 0.0, 2.0)?;
            range(&name("clump"), g.clump, 0.0, 1.0)?;
            if let Some(mix) = &g.mix {
                range(&name("mix.share"), mix.share, 0.0, 1.0)?;
                if mix.kind == 0 || usize::from(mix.kind) > self.grass.len() {
                    return Err(format!("{}: no grass kind {}", name("mix.kind"), mix.kind));
                }
            }
        }
        if self.details.len() > DETAIL_MAX_SETS {
            return Err(format!("details take at most {DETAIL_MAX_SETS} sets"));
        }
        for (i, set) in self.details.iter().enumerate() {
            let at = |field: &str| format!("details.{i} ({}): {field}", set.id);
            if set.id.is_empty() || self.details[..i].iter().any(|s| s.id == set.id) {
                return Err(at("id must be set and unique"));
            }
            if !(1..=64).contains(&set.cells) {
                return Err(at("cells must be 1–64"));
            }
            if set.pieces.is_empty() || set.pieces.len() > DETAIL_MAX_PIECES {
                return Err(at(&format!("takes 1–{DETAIL_MAX_PIECES} pieces")));
            }
            for (n, piece) in set.pieces.iter().enumerate() {
                let name = |field: &str| at(&format!("pieces.{n} ({}) {field}", piece.name));
                if piece.name.is_empty() || set.pieces[..n].iter().any(|p| p.name == piece.name) {
                    return Err(name("name must be set and unique"));
                }
                if piece.group.is_empty() {
                    return Err(name("group must be set"));
                }
                let fits = |axis: usize| {
                    piece.span[axis] >= 1 && piece.cell[axis] + piece.span[axis] <= set.cells
                };
                if !(fits(0) && fits(1)) {
                    return Err(name("must lie within the atlas"));
                }
                range(&name("size"), piece.size[0], 0.02, 32.0)?;
                range(&name("size"), piece.size[1], piece.size[0], 32.0)?;
                range(&name("relief"), piece.relief, 0.0, 1.0)?;
            }
        }
        let b = &self.bloom;
        range("bloom.strength", b.strength, 0.0, 2.0)?;
        range("bloom.threshold", b.threshold, 0.0, 8.0)?;
        range("bloom.knee", b.knee, 0.0, 2.0)?;
        range("bloom.radius", b.radius, 0.0, 8.0)?;
        let c = &self.contact;
        range("contact.strength", c.strength, 0.0, 1.0)?;
        range("contact.radius", c.radius, 0.1, 8.0)?;
        range("contact.bias", c.bias, 0.0, 1.0)?;
        // The old editor's atmosphere schema.
        let a = &self.atmosphere;
        range("atmosphere.density", a.density, 0.0, 0.08)?;
        range("atmosphere.shaftDensity", a.shaft_density, 0.0, 0.01)?;
        range("atmosphere.baseHeight", a.base_height, -32.0, 64.0)?;
        range("atmosphere.heightFalloff", a.height_falloff, 0.5, 24.0)?;
        range("atmosphere.sunStrength", a.sun_strength, 0.0, 3.0)?;
        range("atmosphere.noiseScale", a.noise_scale, 0.01, 0.5)?;
        range("atmosphere.noiseStrength", a.noise_strength, 0.0, 1.0)?;
        range("atmosphere.driftSpeed", a.drift_speed, 0.0, 3.0)?;
        range("atmosphere.overheadStrength", a.overhead_strength, 0.0, 1.0)?;
        if let Some(e) = a.shaft_elevation {
            range("atmosphere.shaftElevation", e, 10.0, 90.0)?;
        }
        if let Some(m) = &self.motes {
            range("motes.dust", m.dust as f32, 0.0, 8192.0)?;
            range("motes.dustBrightness", m.dust_brightness, 0.0, 20.0)?;
            range("motes.leaves", m.leaves as f32, 0.0, 2048.0)?;
            range("motes.leafSize", m.leaf_size, 0.05, 10.0)?;
            range("motes.snow", m.snow as f32, 0.0, 20000.0)?;
            range("motes.rain", m.rain as f32, 0.0, 20000.0)?;
            if m.leaves > 0 && m.leaf_texture.is_none() {
                return Err("motes.leaves needs motes.leafTexture".into());
            }
        }
        range(
            "atmosphere.wind",
            a.wind[0].abs().max(a.wind[1].abs()),
            0.0,
            10.0,
        )?;
        range("groundCover.radius", self.ground_cover.radius, 0.0, 32.0)?;
        range("groundCover.strength", self.ground_cover.strength, 0.0, 1.0)?;
        if let Some(fog) = &self.fog {
            fog.validate()?;
        }
        Ok(())
    }
}

/// Reach of a tree's ground cover, world units × its scale (old `mapScene`).
pub const TREE_COVER_RADIUS: f32 = 3.0;

// --- Resolved values -----------------------------------------------------------------

/// What the shaders light with, for one biome at one hour.
#[derive(Debug, Clone, PartialEq)]
pub struct Lighting {
    /// Unit vector towards the sun.
    pub sun_direction: Vec3,
    /// Linear irradiance of the sun (colour × intensity) before canopy clouds.
    pub sun: Vec3,
    /// The sun's colour and intensity separately (`sun = sun_color · sun_intensity`).
    pub sun_color: Vec3,
    pub sun_intensity: f32,
    /// Flat ambient irradiance (`ambientLightColor`).
    pub ambient: Vec3,
    /// Hemisphere irradiance from the sky (none from below: the ground's bounce added
    /// almost nothing and was removed, D121).
    pub sky: Vec3,
    /// Background colour behind the world (linear, may exceed 1).
    pub background: Vec3,
    /// Terrain's ambient probe (up, horizon, down).
    pub ground_probe: [Vec3; 3],
    /// Environment radiance SH, already scaled by its intensity.
    pub environment: [Vec3; 9],
    /// The average brightness reflections are normalised by under the Unreal model
    /// ([`UnrealLight::reflection_average`]); 0: none.
    pub reflection_average: f32,
    /// Unreal's screen-space ambient occlusion ([`UnrealLight::ambient_occlusion`]).
    pub occlusion: Option<crate::occlusion::Settings>,
    pub shadow_softness: f32,
    /// The sun's apparent width, degrees ([`BiomeLight::shadow_spread`]).
    pub shadow_spread: f32,
    /// The canyons' shade ([`BiomeLight::canyon_shade`]) and what the ambient light
    /// keeps in it (linear).
    pub canyon_shade: f32,
    pub canyon_shade_tint: Vec3,
    /// Rime on the scenery ([`BiomeLight::frost`]).
    pub frost: f32,
    /// Metres over a giant's base above which it casts no shadow
    /// ([`BiomeLight::shadow_ceiling`]).
    pub shadow_ceiling: f32,
    /// The light on live models alone, when the atmosphere gives them one
    /// ([`UnitLight`]).
    pub units: Option<UnitLighting>,
    /// The Unreal model's exposure (docs/renderer.md, the Unreal lighting model, D182); 0 under the old model.
    pub exposure: f32,
    /// The stationary sun's dynamic shadow distance, metres
    /// ([`UnrealLight::dynamic_shadow_distance`]); 0: none.
    pub dynamic_shadow_distance: f32,
    /// The Unreal model's fog of war look; none: the game's own.
    pub fog_of_war: Option<FogOfWarLook>,
    /// Unreal's shadow cascades for the sun; none: the one fitted map.
    pub cascades: Option<UnrealCascades>,
    /// The Unreal model's passes after the tone mapper; none without.
    pub finish: Option<FinishLook>,
    pub canopy: Canopy,
    pub grade: Grade,
    /// The world fog (none unless the biome or the map sets one).
    pub fog: crate::world_fog::WorldFog,
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Hours wrapped to 0–24.
pub fn wrap_hour(hour: f32) -> f32 {
    if hour.is_finite() {
        hour.rem_euclid(24.0)
    } else {
        0.0
    }
}

/// Weight of the night palette at `hour` (0 by day, 1 by night).
pub fn night_weight(phases: &Phases, hour: f32) -> f32 {
    let h = wrap_hour(hour);
    if h >= phases.dawn_end && h <= phases.dusk_start {
        0.0
    } else if h >= phases.dusk_end || h <= phases.dawn_start {
        1.0
    } else if h < phases.dawn_end {
        1.0 - smoothstep(
            0.0,
            1.0,
            (h - phases.dawn_start) / (phases.dawn_end - phases.dawn_start),
        )
    } else {
        smoothstep(
            0.0,
            1.0,
            (h - phases.dusk_start) / (phases.dusk_end - phases.dusk_start),
        )
    }
}

/// The clock orbit turned and scaled by the biome (old `Sky.apply` with
/// `daytimeDirection`): a unit vector towards the sun.
pub fn sun_direction(hour: f32, turn_degrees: f32, height: f32) -> Vec3 {
    let phase = (wrap_hour(hour) - 12.0) * std::f32::consts::PI / 12.0;
    let azimuth = -std::f32::consts::FRAC_PI_4 + phase;
    let elevation = (50.0 + 10.0 * (phase * 2.0).cos()).to_radians();
    let d = Vec3::new(
        elevation.cos() * azimuth.sin(),
        elevation.sin(),
        elevation.cos() * azimuth.cos(),
    );
    let d = glam::Quat::from_rotation_y(turn_degrees.to_radians()) * d;
    let azimuth = d.x.atan2(d.z);
    let elevation = (d.y.clamp(-1.0, 1.0).asin() * height / 60.0).min(1.48);
    Vec3::new(
        elevation.cos() * azimuth.sin(),
        elevation.sin(),
        elevation.cos() * azimuth.cos(),
    )
}

impl Lighting {
    /// The biome's light at `hour`.
    pub fn resolve(lighting: &LightingConfig, biome: &BiomeConfig, hour: f32) -> Self {
        let set = biome
            .daylight
            .profile(lighting)
            .expect("a checked look names a known daylight profile");
        let sample = set.at(&lighting.phases, lighting.toning.as_ref(), hour);
        let noon = set.noon();
        let ((sun_rgb, sun_m), (ambient_rgb, ambient_m), (sky_rgb, sky_m)) =
            (sample.sun, sample.ambient, sample.sky);
        let l = &biome.light;
        let hemisphere = sky_m * l.fill_strength;
        let probe = |c: [f32; 3]| Vec3::from_array(c);
        let env = &lighting.environment;
        let out = Self {
            sun_direction: sun_direction(hour, l.sun_direction, l.sun_height),
            sun: sun_rgb * l.sun_tint.linear() * sun_m * l.sun_strength,
            sun_color: sun_rgb * l.sun_tint.linear(),
            sun_intensity: sun_m * l.sun_strength,
            ambient: ambient_rgb * l.ambient_tint.linear() * ambient_m * l.ambient_strength,
            sky: sky_rgb * l.sky_tint.linear() * hemisphere,
            background: sky_rgb * sky_m,
            ground_probe: [
                probe(lighting.ground_probe.up),
                probe(lighting.ground_probe.side),
                probe(lighting.ground_probe.down),
            ],
            // The environment's light is the sky light's shape (D121): it follows the
            // atmosphere's ambient (its tint and strength) and the hour as the flat
            // ambient does, times the atmosphere's `environmentStrength`.
            environment: {
                let day = noon.ambient.0 * noon.ambient.1;
                let follow = ambient_rgb * ambient_m * l.ambient_tint.linear() * l.ambient_strength
                    / day.max(Vec3::splat(1e-4));
                env.irradiance
                    .map(|c| Vec3::from_array(c) * env.intensity * l.environment_strength * follow)
            },
            reflection_average: 0.0,
            occlusion: None,
            shadow_softness: l.shadow_softness,
            shadow_spread: l.shadow_spread,
            canyon_shade: l.canyon_shade,
            canyon_shade_tint: l.canyon_shade_tint.map_or(Vec3::ZERO, Hex::linear),
            shadow_ceiling: l.shadow_ceiling,
            frost: l.frost,
            units: l.units.map(|u| {
                // Held at noon's light when it does not follow the hour.
                let held = u.follows_daylight == Some(false);
                let (sun, sun_m, ambient, ambient_m, at) = if held {
                    (noon.sun.0, noon.sun.1, noon.ambient.0, noon.ambient.1, 12.0)
                } else {
                    (sun_rgb, sun_m, ambient_rgb, ambient_m, hour)
                };
                let own = u.key_direction.is_some() || u.key_height.is_some();
                UnitLighting {
                    key: sun * u.key_tint.linear() * sun_m * u.key_strength,
                    direction: sun_direction(
                        at,
                        u.key_direction.unwrap_or(l.sun_direction),
                        u.key_height.unwrap_or(l.sun_height),
                    ),
                    follows_sun: !own && !held,
                    fill: ambient * u.fill_tint.linear() * ambient_m * u.fill_strength,
                }
            }),
            exposure: 0.0,
            dynamic_shadow_distance: 0.0,
            fog_of_war: None,
            cascades: None,
            finish: None,
            canopy: biome.canopy,
            grade: biome.grade.clone(),
            fog: {
                let mut fog = crate::world_fog::WorldFog::of(biome.fog.as_ref());
                // Fog colours are authored by day: they follow the hour's ambient light
                // (its dimming and its dawn, dusk and night tones) unless told not to.
                if biome
                    .fog
                    .as_ref()
                    .is_some_and(|f| f.follows_daylight != Some(false))
                {
                    let day = noon.ambient.0 * noon.ambient.1;
                    let now = ambient_rgb * ambient_m;
                    let follow = (now / day.max(Vec3::splat(1e-4))).min(Vec3::splat(4.0));
                    fog.distance_color *= follow;
                    fog.height_color *= follow;
                }
                fog
            },
        };
        match l.unreal {
            Some(u) => out.unreal(&u),
            None => out,
        }
    }

    /// The Unreal model (under trial, docs/renderer.md, the Unreal lighting model, D182): the sun and the sky light as
    /// Unreal takes them, nothing else; the frame's flag and the exposure follow.
    fn unreal(mut self, u: &UnrealLight) -> Self {
        let color = Vec3::from_array(u.sun_color);
        self.sun_direction = Vec3::from_array(u.sun_direction).normalize_or(Vec3::Y);
        self.sun_color = color;
        self.sun_intensity = u.sun_intensity;
        self.sun = color * u.sun_intensity;
        // `ambient` carries the lower hemisphere under this model (lighting.wgsl).
        self.ambient = Vec3::from_array(u.lower_color) * u.sky_intensity;
        self.sky = Vec3::from_array(u.sky_color) * u.sky_intensity;
        self.background = self.sky;
        // The sky light as the environment's harmonics: its light and its reflections.
        let k = u.sky_intensity;
        self.environment = match u.sky_sh {
            Some(sh) => sh.map(|c| Vec3::from_array(c) * k),
            None => {
                // An upper colour over a lower one: the constant and the up-down terms.
                let (up, down) = (self.sky, self.ambient);
                let mut e = [Vec3::ZERO; 9];
                e[0] = (up + down) * 0.5 * (4.0 * std::f32::consts::PI).sqrt();
                e[1] = (up - down) * 0.5 * 0.488_603 * 2.0 * std::f32::consts::PI;
                e
            }
        };
        self.reflection_average = u.reflection_average.unwrap_or(0.0).max(0.0);
        self.occlusion = u.ambient_occlusion;
        self.canyon_shade = 0.0;
        self.units = None;
        self.exposure = u.exposure.max(1e-6);
        self.dynamic_shadow_distance = u.dynamic_shadow_distance.unwrap_or(0.0).max(0.0);
        self.fog_of_war = u.fog_of_war;
        self.cascades = u
            .shadow_cascades
            .filter(|_| self.dynamic_shadow_distance > 0.0);
        self.finish = u.finish;
        self
    }
}

/// The canopy pattern's drift and the sun's transmission through moving cover at
/// `seconds` (old `canopyLayer`).
pub fn canopy_motion(canopy: &Canopy, seconds: f32) -> ([f32; 2], f32) {
    let t = seconds * canopy.speed;
    let a = canopy.sway / canopy.scale;
    let offset = [
        (0.31 * t).sin() * a + (0.073 * t).sin() * a * 0.5,
        (0.23 * t).cos() * a,
    ];
    let cloud =
        0.5 + 0.3 * (0.075 * t + canopy.seed as f32 * 0.013).sin() + 0.2 * (0.031 * t + 1.7).sin();
    (offset, (1.0 - canopy.cloud_shadow * cloud).clamp(0.0, 1.0))
}

// --- Canopy pattern ------------------------------------------------------------------

/// The canopy's shade pattern (old `canopyLayer`): a tileable `size`² R8 mask, 1 where the
/// crowns shade the ground. Coverage picks the threshold from the sorted noise so the
/// shaded fraction is exact.
pub fn canopy_pattern(canopy: &Canopy, size: u32) -> Vec<u8> {
    let n = (size * size) as usize;
    let mut values = Vec::with_capacity(n);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = (x as f32 / size as f32, y as f32 / size as f32);
            values.push(
                canopy_field(u * 4.0, v * 4.0, 4, canopy.seed) * 0.82
                    + canopy_field(u * 12.0, v * 12.0, 12, canopy.seed.wrapping_add(31)) * 0.18,
            );
        }
    }
    let mut sorted = values.clone();
    sorted.sort_by(f32::total_cmp);
    let threshold = sorted[((1.0 - canopy.coverage) * (n - 1) as f32) as usize];
    values
        .iter()
        .map(|&value| {
            let t = (0.5 + (value - threshold) / canopy.softness).clamp(0.0, 1.0);
            (t * t * (3.0 - 2.0 * t) * 255.0).round() as u8
        })
        .collect()
}

/// Periodic value noise of the canopy (old `canopyLayer.field`).
fn canopy_field(u: f32, v: f32, period: i64, seed: u32) -> f32 {
    let hash = |ix: i64, iy: i64| -> f32 {
        let x = ix.rem_euclid(period) as u32;
        let y = iy.rem_euclid(period) as u32;
        let mut n = x.wrapping_add(seed).wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
        n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
        (n ^ (n >> 16)) as f32 / u32::MAX as f32
    };
    let (x0, y0) = (u.floor(), v.floor());
    let (fx, fy) = (u - x0, v - y0);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (ix, iy) = (x0 as i64, y0 as i64);
    let a = hash(ix, iy);
    let b = hash(ix + 1, iy);
    let c = hash(ix, iy + 1);
    let d = hash(ix + 1, iy + 1);
    (a + (b - a) * sx) + ((c + (d - c) * sx) - (a + (b - a) * sx)) * sy
}

/// Where sunlight scatters within the canopy's openings (old `canopyMask` green): the
/// unshaded part of [`canopy_pattern`] feathered by a finer noise, so shafts stay sparse
/// even in a large clearing. R8, `size`².
pub fn canopy_openings(canopy: &Canopy, size: u32) -> Vec<u8> {
    let shade = canopy_pattern(canopy, size);
    shade
        .iter()
        .enumerate()
        .map(|(i, &alpha)| {
            let (u, v) = (
                (i as u32 % size) as f32 / size as f32,
                (i as u32 / size) as f32 / size as f32,
            );
            let gap = ((canopy_field(u * 16.0, v * 16.0, 16, canopy.seed.wrapping_add(91)) - 0.58)
                / 0.2)
                .clamp(0.0, 1.0);
            (f32::from(255 - alpha) * gap * gap * (3.0 - 2.0 * gap)).round() as u8
        })
        .collect()
}

// --- Colour grade --------------------------------------------------------------------

/// Edge length of the baked grade volume.
pub const GRADE_SIZE: u32 = 32;

/// The biome finish (old `gradeBiome`, without the vignette, which depends on the screen
/// position) applied to a display-space colour.
pub fn grade_color(g: &Grade, c: Vec3) -> Vec3 {
    let luminance = |c: Vec3| c.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    let mut c = c;
    let peak = c.max_element();
    let w = if g.exposure > 1.0 {
        1.0 - smoothstep(0.45, 0.9, peak)
    } else {
        1.0
    };
    c *= 1.0 + (g.exposure - 1.0) * w;
    let l = luminance(c);
    let shadow = g.shadow_tint.display();
    let mut tint = shadow.lerp(g.highlight_tint.display(), smoothstep(0.2, 0.85, l));
    tint /= luminance(tint).max(0.01);
    c *= Vec3::ONE.lerp(tint, g.split_strength);
    let chroma = c.max_element() - c.min_element();
    let sat = if g.saturation > 1.0 {
        1.0 + (g.saturation - 1.0) * (1.0 - smoothstep(0.15, 0.65, chroma))
    } else {
        g.saturation
    };
    c = Vec3::splat(luminance(c)).lerp(c, sat);
    c = 0.18 * (c.max(Vec3::ZERO) / 0.18).powf(g.contrast);
    let peak = c.max_element();
    if g.highlight_shoulder > 0.0 && peak > 0.9 {
        c *= (0.9 + 0.1 * (1.0 - (-(peak - 0.9) / 0.1).exp())) / peak;
    }
    c
}

/// Bakes the display-space grade into a [`GRADE_SIZE`]³ RGBA8 volume (red fastest).
pub fn bake_grade(grade: &Grade) -> Vec<u8> {
    let n = GRADE_SIZE;
    let mut out = Vec::with_capacity((n * n * n * 4) as usize);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let c = Vec3::new(r as f32, g as f32, b as f32) / (n - 1) as f32;
                // A look-up table stands alone: the Unreal path looks it up with its toned,
                // display-encoded colour.
                let c = match &grade.lut {
                    Some(lut) => c.lerp(lut.sample(c), lut.intensity),
                    None => grade_color(grade, c),
                }
                .clamp(Vec3::ZERO, Vec3::ONE);
                out.extend(c.to_array().map(|v| (v * 255.0).round() as u8));
                out.push(255);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3, eps: f32) -> bool {
        (a - b).abs().max_element() <= eps
    }

    fn lighting() -> LightingConfig {
        let day = DaytimeLook {
            ambient: DaytimeColor {
                rgb: [245.0, 248.0, 245.0],
                multiplier: 3.0,
            },
            sky: DaytimeColor {
                rgb: [222.0, 233.0, 249.0],
                multiplier: 1.5,
            },
            sun: DaytimeColor {
                rgb: [255.0; 3],
                multiplier: 3.2,
            },
        };
        let night = DaytimeLook {
            sun: DaytimeColor {
                rgb: [213.0, 225.0, 250.0],
                multiplier: 2.2,
            },
            ..day
        };
        LightingConfig {
            toning: None,
            daylight: BTreeMap::from([("test".to_owned(), Daylight::phased(day, night))]),
            phases: Phases {
                dawn_start: 5.8,
                dawn_end: 6.2,
                dusk_start: 17.8,
                dusk_end: 18.2,
            },
            ground_probe: GroundProbe {
                up: [1.0; 3],
                side: [0.5; 3],
                down: [0.25; 3],
            },
            environment: EnvironmentProbe {
                intensity: 0.5,
                irradiance: [[1.0, 0.0, 0.0]; 9],
            },
            shadow: ShadowConfig {
                resolution: 2048,
                below: 6.0,
                above: 12.0,
                padding: 2.0,
                step: 4.0,
            },
        }
    }

    fn layer() -> GroundLayer {
        GroundLayer {
            albedo: "a".into(),
            normal: "n".into(),
            tiling: 1.0,
            blend: 0.5,
            edge: 0.0,
            breakup: 0.0,
            fade: 0.0,
            tint: white(),
            edges: None,
        }
    }

    fn biome() -> BiomeConfig {
        BiomeConfig {
            description: None,
            preview: None,
            name: "Test".into(),
            daylight: "test".into(),
            light: BiomeLight {
                sun_tint: Hex([255; 3]),
                sun_strength: 1.0,
                sun_direction: -100.0,
                sun_height: 45.0,
                ambient_tint: Hex([255; 3]),
                ambient_strength: 0.3,
                sky_tint: Hex([0xe0, 0xee, 0xff]),
                fill_strength: 0.8,
                shadow_softness: 3.0,
                shadow_spread: 0.0,
                canyon_shade: 0.0,
                canyon_shade_tint: None,
                frost: 0.0,
                shadow_ceiling: 75.0,
                units: None,
                environment_strength: 1.0,
                unreal: None,
            },
            canopy: Canopy {
                height: 140.0,
                scale: 240.0,
                coverage: 0.55,
                softness: 0.22,
                strength: 0.14,
                sky_shade: 1.0,
                sway: 1.2,
                speed: 0.35,
                cloud_shadow: 0.0,
                seed: 731,
            },
            grade: Grade {
                exposure: 1.0,
                contrast: 1.0,
                saturation: 1.0,
                highlight_shoulder: 0.0,
                shadow_tint: white(),
                highlight_tint: white(),
                split_strength: 0.0,
                vignette: 0.0,
                lut: None,
            },
            bloom: Bloom {
                strength: 0.0,
                threshold: 1.6,
                knee: 0.15,
                radius: 1.5,
            },
            contact: Contact {
                strength: 0.4,
                radius: 1.2,
                bias: 0.07,
            },
            atmosphere: Atmosphere {
                enabled: false,
                color: white(),
                sun_tint: None,
                density: 0.0,
                shaft_density: 0.0,
                base_height: 1.0,
                height_falloff: 4.0,
                sun_strength: 1.0,
                noise_scale: 0.09,
                noise_strength: 0.65,
                drift_speed: 0.35,
                overhead_strength: 1.0,
                shaft_elevation: None,
                wind: calm_wind(),
            },
            terrain: TerrainLayers {
                soil: layer(),
                grass: layer(),
                dirt: layer(),
                waterbed: layer(),
                stones: layer(),
                rock: layer(),
                extra: Vec::new(),
            },
            water: "w".into(),
            shallow_water: None,
            surroundings: Surroundings {
                floor_texture: "f".into(),
                floor_color: white(),
                haze_color: white(),
                haze_start: 170.0,
                haze_end: 850.0,
                forest: None,
            },
            ground_cover: GroundCover {
                radius: 1.3,
                strength: 0.8,
            },
            motes: None,
            blocks: None,
            grass: Vec::new(),
            details: Vec::new(),
            ambience: None,
            fog: None,
            atmosphere_id: String::new(),
            weather: None,
        }
    }

    #[test]
    fn noon_light_matches_the_old_numbers() {
        let lit = Lighting::resolve(&lighting(), &biome(), 12.0);
        // Old game, vibrant forest at noon: azimuth −145°, elevation 45°.
        assert!(close(
            lit.sun_direction,
            Vec3::new(-0.40558, std::f32::consts::FRAC_1_SQRT_2, -0.57923),
            1e-4
        ));
        assert!(close(lit.sun, Vec3::splat(3.2), 1e-5));
        assert!(close(lit.ambient, Vec3::new(0.8218, 0.8448, 0.8218), 1e-3));
        assert!(close(lit.sky, Vec3::new(0.6534, 0.8360, 1.1368), 1e-3));
        // The environment at its intensity, following the white ambient's strength.
        assert!(close(lit.environment[0], Vec3::new(0.15, 0.0, 0.0), 1e-6));
    }

    /// A keyed profile blends linearly between its keys and wraps past midnight; one key
    /// holds all day; noon is the keys at 12:00.
    #[test]
    fn keyed_daylight_blends_and_wraps() {
        let color = |m: f32| DaytimeColor {
            rgb: [255.0; 3],
            multiplier: m,
        };
        let key = |hour: f32, m: f32| DaylightKey {
            hour,
            until: None,
            mood: None,
            ambient: color(m),
            sky: color(m),
            sun: color(m),
        };
        let phases = lighting().phases;
        let profile = Daylight {
            day: None,
            night: None,
            keys: vec![key(6.0, 2.0), key(18.0, 4.0)],
        };
        let sun = |h: f32| profile.at(&phases, None, h).sun.1;
        assert!((sun(12.0) - 3.0).abs() < 1e-5);
        assert!((sun(0.0) - 3.0).abs() < 1e-5);
        assert!((sun(3.0) - 2.5).abs() < 1e-5);
        assert!((sun(21.0) - 3.5).abs() < 1e-5);
        assert!((profile.noon().sun.1 - 3.0).abs() < 1e-5);
        let held = Daylight {
            keys: vec![key(4.0, 1.5)],
            ..profile.clone()
        };
        assert!((held.at(&phases, None, 15.0).ambient.1 - 1.5).abs() < 1e-5);
        let mut lighting = lighting();
        lighting.daylight.insert("keyed".into(), profile.clone());
        assert!(lighting.validate().is_ok());
        let mut both = profile;
        both.day = Some(lighting.daylight["test"].day.unwrap());
        lighting.daylight.insert("both".into(), both);
        assert!(lighting.validate().is_err());
    }

    /// Moods hold their light until their end and blend into the next over the
    /// transition; a hold may wrap past midnight; holds may not reach the next key.
    #[test]
    fn moods_hold_then_blend() {
        let color = |m: f32| DaytimeColor {
            rgb: [255.0; 3],
            multiplier: m,
        };
        let mood = |hour: f32, until: f32, m: f32| DaylightKey {
            hour,
            until: Some(until),
            mood: Some("day".into()),
            ambient: color(m),
            sky: color(m),
            sun: color(m),
        };
        let phases = lighting().phases;
        // Day 8–17 at 4, night 21–5 at 1 (over midnight).
        let profile = Daylight {
            day: None,
            night: None,
            keys: vec![mood(8.0, 17.0, 4.0), mood(21.0, 5.0, 1.0)],
        };
        assert_eq!(profile.check(), Ok(()));
        let sun = |h: f32| profile.at(&phases, None, h).sun.1;
        assert!((sun(12.0) - 4.0).abs() < 1e-5);
        assert!((sun(17.0) - 4.0).abs() < 1e-5);
        assert!((sun(19.0) - 2.5).abs() < 1e-5);
        assert!((sun(23.0) - 1.0).abs() < 1e-5);
        assert!((sun(3.0) - 1.0).abs() < 1e-5);
        assert!((sun(6.5) - 2.5).abs() < 1e-5);
        let mut overlapping = profile.clone();
        overlapping.keys[0].until = Some(22.0);
        assert!(overlapping.check().is_err());
        let mut unknown = profile;
        unknown.keys[0].mood = Some("noon".into());
        assert!(unknown.check().is_err());
        // One static mood holds all day.
        let frozen = Daylight {
            day: None,
            night: None,
            keys: vec![mood(0.0, 24.0, 0.5)],
        };
        assert_eq!(frozen.check(), Ok(()));
        assert!((frozen.at(&phases, None, 13.0).sun.1 - 0.5).abs() < 1e-5);
    }

    #[test]
    fn dawn_and_dusk_blend_the_palettes() {
        let phases = lighting().phases;
        assert_eq!(night_weight(&phases, 12.0), 0.0);
        assert_eq!(night_weight(&phases, 2.0), 1.0);
        assert_eq!(night_weight(&phases, 26.0), 1.0);
        assert!((night_weight(&phases, 6.0) - 0.5).abs() < 1e-5);
        assert!((night_weight(&phases, 18.0) - 0.5).abs() < 1e-5);
        let dusk = Lighting::resolve(&lighting(), &biome(), 18.0);
        assert!(dusk.sun.x < 3.2 && dusk.sun.x > 2.2 * 0.6);
        // The default orbit: elevation 60° at noon, 40° at six.
        let noon = sun_direction(12.0, 0.0, 60.0);
        assert!((noon.y - 60f32.to_radians().sin()).abs() < 1e-5);
        assert!((sun_direction(6.0, 0.0, 60.0).y - 40f32.to_radians().sin()).abs() < 1e-5);
    }

    /// The unit light follows the hour as the sun does, keeps the sun's path unless
    /// given its own, and holds noon's light when it does not follow the daylight.
    #[test]
    fn the_unit_light_follows_the_hour_like_the_main_light() {
        let mut b = biome();
        assert_eq!(Lighting::resolve(&lighting(), &b, 12.0).units, None);
        let unit = UnitLight {
            key_tint: Hex([255, 255, 255]),
            key_strength: 1.0,
            key_direction: None,
            key_height: None,
            fill_tint: Hex([255, 255, 255]),
            fill_strength: 0.5,
            follows_daylight: None,
        };
        b.light.units = Some(unit);
        let at = |b: &BiomeConfig, hour: f32| Lighting::resolve(&lighting(), b, hour);
        let (noon, night) = (at(&b, 12.0), at(&b, 23.0));
        let (n, m) = (noon.units.unwrap(), night.units.unwrap());
        assert!(n.follows_sun && n.direction == noon.sun_direction);
        // Its key is the sun's at the strengths' ratio, at noon and by night alike.
        let ratio = b.light.sun_strength;
        assert!((n.key * ratio).distance(noon.sun) < 1e-4);
        assert!((m.key * ratio).distance(night.sun) < 1e-4);
        assert!(m.key.distance(n.key) > 1e-3);
        b.light.units = Some(UnitLight {
            follows_daylight: Some(false),
            key_direction: Some(40.0),
            ..unit
        });
        let held = at(&b, 23.0).units.unwrap();
        let noon_own = at(&b, 12.0).units.unwrap();
        assert!(!held.follows_sun);
        assert_eq!(
            (held.key, held.direction),
            (noon_own.key, noon_own.direction)
        );
        assert!(held.key.distance(n.key) < 1e-4);
    }

    #[test]
    fn validation_follows_the_old_ranges() {
        let lighting = lighting();
        assert_eq!(biome().validate(&lighting), Ok(()));
        let mut bad = biome();
        bad.light.sun_height = 5.0;
        assert!(bad.validate(&lighting).unwrap_err().contains("sunHeight"));
        let mut bad = biome();
        bad.daylight = "missing".into();
        assert!(bad.validate(&lighting).is_err());
        let mut bad = biome();
        bad.canopy.coverage = 1.0;
        assert!(bad.validate(&lighting).is_err());
        let mut bad_lighting = lighting.clone();
        bad_lighting.shadow.resolution = 1000;
        assert!(bad_lighting.validate().is_err());
        assert!(parse_hex("#12345g").is_none());
        assert_eq!(parse_hex("#ff8000"), Some(Hex([255, 128, 0])));
        let error = serde_json::from_str::<BiomeLight>(r##"{"sunTint":"#fff"}"##);
        assert!(error.is_err());
    }

    #[test]
    fn detail_sets_are_checked_piece_by_piece() {
        let lighting = lighting();
        let piece = |name: &str, cell: [u32; 2], span: [u32; 2]| DetailPiece {
            name: name.into(),
            group: "stones".into(),
            cell,
            span,
            size: [0.4, 1.2],
            relief: 0.05,
        };
        let set = |pieces: Vec<DetailPiece>| DetailSet {
            id: "test".into(),
            name: "Test".into(),
            albedo: "a".into(),
            relief: None,
            cells: 4,
            pieces,
            bases: false,
        };
        let with = |sets: Vec<DetailSet>| {
            let mut biome = biome();
            biome.details = sets;
            biome.validate(&lighting)
        };
        let good = set(vec![
            piece("slab", [0, 0], [2, 2]),
            piece("chip", [3, 3], [1, 1]),
        ]);
        assert_eq!(with(vec![good.clone()]), Ok(()));
        assert_eq!(good.groups(), ["stones"]);
        assert_eq!(good.piece("chip").map(|(i, _)| i), Some(1));
        // A piece off the atlas, a name twice, a set twice, a size the wrong way round.
        let off = with(vec![set(vec![piece("slab", [3, 0], [2, 1])])]);
        assert!(off.unwrap_err().contains("within the atlas"));
        let twice = set(vec![
            piece("slab", [0, 0], [1, 1]),
            piece("slab", [1, 0], [1, 1]),
        ]);
        assert!(with(vec![twice]).unwrap_err().contains("unique"));
        assert!(with(vec![good.clone(), good.clone()]).is_err());
        let mut backwards = good.clone();
        backwards.pieces[0].size = [2.0, 1.0];
        assert!(with(vec![backwards]).unwrap_err().contains("size"));
        assert!(with(vec![set(Vec::new())]).is_err());
    }

    #[test]
    fn a_neutral_grade_is_the_identity() {
        let grade = biome().grade;
        let volume = bake_grade(&grade);
        assert_eq!(volume.len(), (GRADE_SIZE.pow(3) * 4) as usize);
        for (i, texel) in volume.chunks_exact(4).enumerate() {
            let i = i as u32;
            let expect =
                [i % 32, (i / 32) % 32, i / 1024].map(|v| (v as f32 / 31.0 * 255.0).round() as u8);
            assert_eq!(&texel[..3], &expect);
        }
    }

    #[test]
    fn grading_moves_colours_as_configured() {
        let mut grade = biome().grade;
        grade.saturation = 0.0;
        let grey = grade_color(&grade, Vec3::new(1.0, 0.0, 0.0));
        assert!((grey.x - grey.y).abs() < 1e-6 && (grey.y - grey.z).abs() < 1e-6);
        let mut grade = biome().grade;
        grade.shadow_tint = Hex([0x40, 0x40, 0xff]);
        grade.split_strength = 1.0;
        let tinted = grade_color(&grade, Vec3::splat(0.1));
        assert!(tinted.z > tinted.x);
    }

    #[test]
    fn the_canopy_pattern_covers_the_configured_fraction() {
        let canopy = biome().canopy;
        let pattern = canopy_pattern(&canopy, 64);
        let shaded = pattern.iter().filter(|&&v| v >= 128).count() as f32 / pattern.len() as f32;
        assert!((shaded - canopy.coverage).abs() < 0.05, "{shaded}");
        let (offset, transmission) = canopy_motion(&canopy, 10.0);
        assert!(offset[0].abs() < canopy.sway / canopy.scale * 1.5);
        assert_eq!(transmission, 1.0);
    }
}
