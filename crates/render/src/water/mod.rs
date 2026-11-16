//! Water (renderer §4.6): a stylised surface redesigned for this renderer, with the old
//! game's data model and its unit wakes carried over.
//!
//! - **Data**: the terrain's per-vertex bed and water heights, a per-cell flow grid
//!   (direction, foam, profile index; the map's `waterFlow`) and a profile table: slot 0
//!   is the biome's water, slots 1–255 the map's own profiles, so painting a river never
//!   recolours other lakes (old `waterSurface`).
//! - **Surface**: one vertex per world unit over the cells the old game drew (a cell is
//!   wet when its centre or a corner lies within 0.15 of the water), in 32-cell chunks
//!   culled on the CPU. Swells move the vertices with a depth-scaled amplitude that never
//!   changes phase (`water.wgsl`).
//! - **Depth**: everything under the surface is seen through the water by `scene_out`
//!   (`frame.wgsl`): the bed, walls and wading units darken towards the profile's body
//!   colour with their depth along the view ([`medium`]).
//! - **Surface**: the reflection (the profile's sky or the shared woodland cube, and the
//!   banks and walls over the water, [`medium::banks`]) by Fresnel, roughened by small
//!   waves carried along the current, the sun's highlight and glints, caustics, shore,
//!   crest and flow foam, ripples from moving bodies ([`ripples`]); a glow at the banks'
//!   feet, cloudy patches and floating motes by the profile (D132).

pub mod gpu;
pub mod medium;
pub mod mirror;
pub mod ripples;

use crate::terrain::{CHUNK, TerrainDesc};

/// `config/water.json`: the textures every water shares (old `sourceReflection` and
/// `SourceCaustics`), as asset ids.
pub const WATER_FILE: &str = "water.json";

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaterConfig {
    /// The woodland sky the water reflects: a data asset of RGBA8 sRGB cube faces
    /// (+X, −X, +Y, −Y, +Z, −Z) for `levels` mips of `size`² down.
    pub reflection: ReflectionConfig,
    /// Texture asset whose albedo drives the caustics on the bed.
    pub caustics: String,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReflectionConfig {
    pub asset: String,
    pub size: u32,
    pub levels: u32,
}

impl WaterConfig {
    /// Reads and checks `config/water.json` under the data folder.
    pub fn load(data: &std::path::Path) -> Result<Self, crate::environment::ConfigError> {
        let path = data
            .join(crate::environment::CONFIG_FOLDER)
            .join(WATER_FILE);
        let file = path.display().to_string();
        let error = |message: String| crate::environment::ConfigError {
            file: file.clone(),
            message,
        };
        let bytes = std::fs::read(&path).map_err(|e| error(e.to_string()))?;
        let config: Self = serde_json::from_slice(&bytes).map_err(|e| error(e.to_string()))?;
        config.validate().map_err(error)?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), String> {
        let r = &self.reflection;
        if !r.size.is_power_of_two()
            || r.size > 1024
            || r.levels == 0
            || (r.size >> (r.levels - 1)) == 0
        {
            return Err("reflection: size must be a power of two up to 1024 with at most log2(size) + 1 levels".into());
        }
        if r.asset.is_empty() || self.caustics.is_empty() {
            return Err("reflection and caustics need asset ids".into());
        }
        Ok(())
    }

    /// Pack entries of the textures.
    pub fn textures(&self) -> gpu::WaterTextures {
        gpu::WaterTextures {
            reflection: Some(gpu::ReflectionCube {
                entry: format!("{}/data.bin", self.reflection.asset),
                size: self.reflection.size,
                levels: self.reflection.levels,
            }),
            caustics: Some(format!("{}/albedo.png", self.caustics)),
        }
    }
}

/// Swells of a profile (old `WaterProfile.waves`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterWaves {
    pub height: f32,
    pub length: f32,
    pub speed: f32,
    pub depth_start: f32,
    pub depth_end: f32,
    pub shallow_strength: f32,
    pub shore_width: f32,
    pub crest_strength: f32,
}

/// Swells of profiles that declare none (old `DEFAULT_WATER_WAVES`).
pub const DEFAULT_WAVES: WaterWaves = WaterWaves {
    height: 0.32,
    length: 12.0,
    speed: 0.65,
    depth_start: 0.45,
    depth_end: 2.5,
    shallow_strength: 0.025,
    shore_width: 0.65,
    crest_strength: 0.22,
};

/// How a body of water looks (a published water profile).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterProfile {
    /// Linear colours.
    pub shallow: [f32; 3],
    pub deep: [f32; 3],
    pub clarity: f32,
    pub ripple_scale: f32,
    pub ripple_strength: f32,
    pub foam_strength: f32,
    pub reflection_strength: f32,
    pub caustic_strength: f32,
    /// Linear colour of the caustics' light; `None` tints sunlight by the shallow colour.
    pub caustic_color: Option<[f32; 3]>,
    pub cloud_strength: f32,
    pub flow_speed: f32,
    /// The sun's sparkle on the ripples (0 none).
    pub glint: f32,
    pub waves: WaterWaves,
    /// Frozen water: shelf width (metres), floes (0–1), cracks (0–1) and the ice's
    /// linear colour; none when the width is 0.
    pub ice: WaterIce,
    /// The sky it reflects; `None` reflects the shared woodland cube.
    pub sky: Option<WaterSky>,
    /// Linear colour of the banks and walls in its reflection.
    pub bank: [f32; 3],
    /// Linear colour of its foam.
    pub foam: [f32; 3],
    /// Bright specks floating on the surface (0 none, 1 many).
    pub motes: f32,
    /// Darker patches in its body (0 none, 1 strong).
    pub patches: f32,
    /// The wind on the open water (D171): how much of it its cat's-paws ruffle, and how
    /// strongly (0 none: glassy everywhere but for the waves). A profile's `calm` sets it
    /// ([`Calm`]).
    pub wind: f32,
}

/// What a profile's `calm` (0 still, 1 wild) makes of its fine fields (D171): the swells'
/// height and the small waves' strength are the profile's own times these, and the wind's
/// cat's-paws come with it. The fine fields are written for the middle (0.5: × 1), so
/// `calm` is one knob over a water whose character they keep.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Calm {
    /// Times the swells' height.
    pub swell: f32,
    /// Times the small waves' strength.
    pub ripples: f32,
    /// The wind on the open water ([`WaterProfile::wind`]).
    pub wind: f32,
}

impl Calm {
    /// A water with no `calm`: its fine fields as they are, no wind.
    pub const NONE: Self = Self {
        swell: 1.0,
        ripples: 1.0,
        wind: 0.0,
    };

    /// The scales of `calm` (clamped to 0–1): still water keeps a tenth of its swells and
    /// a fifth of its small waves, wild water nearly four times the swells and about twice
    /// the waves; the wind grows with it, none on still water.
    pub fn of(calm: f32) -> Self {
        let c = calm.clamp(0.0, 1.0);
        Self {
            swell: 0.1 + 3.6 * c * c,
            ripples: 0.2 + 1.6 * c,
            wind: c,
        }
    }
}

/// The sky a water reflects (linear colours).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WaterSky {
    pub zenith: [f32; 3],
    pub horizon: [f32; 3],
    /// Cloud cover, 0–1.
    pub clouds: f32,
}

/// Banks in a reflection when a profile names no colour: a dark earth (linear).
pub const DEFAULT_BANK: [f32; 3] = [0.035, 0.03, 0.025];

/// Foam when a profile names no colour: pale (linear).
pub const DEFAULT_FOAM: [f32; 3] = [0.76, 0.86, 0.84];

/// The ice of frozen water.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WaterIce {
    pub width: f32,
    pub floes: f32,
    pub cracks: f32,
    pub color: [f32; 3],
}

/// Most profiles a map can use (slot 0 is the biome's).
pub const MAX_PROFILES: usize = 256;

/// The water of a world, beside its terrain (whose bed and water heights it uses).
#[derive(Debug, Clone, PartialEq)]
pub struct WaterDesc {
    /// Slot 0: the biome's water; slot `n`: the map's profile `n`.
    pub profiles: Vec<WaterProfile>,
    /// Under the Unreal lighting model: Unreal's Single Layer Water in place of the
    /// profiles' look (slot 0's `unreal`; D182); `None`: the profiles' own look.
    /// Per cell (`span²`, row index z): flow x and z (128 still), foam, profile slot.
    pub flow: Vec<[u8; 4]>,
    /// The flat pieces lying on the surface (D164): lily pads, floating leaves.
    pub decals: Vec<WaterDecal>,
    pub unreal: Option<UnrealWater>,
}

/// Unreal's Single Layer Water (D182, under trial; `water.wgsl fs_unreal`): a water
/// material's values in metres. The surface only reflects; under it the scene behind is
/// refracted, dimmed through the water's depth and lit by the sun scattered in it.
#[derive(Debug, Clone, PartialEq)]
pub struct UnrealWater {
    /// Per metre, linear.
    pub absorption: [f32; 3],
    pub scattering: [f32; 3],
    /// The scattering's anisotropy (Henyey-Greenstein g).
    pub anisotropy: f32,
    /// The refraction index near and from `refraction_distance` metres on.
    pub refraction_near: f32,
    pub refraction_far: f32,
    pub refraction_distance: f32,
    pub roughness: f32,
    /// The roughness towards grazing.
    pub fresnel_roughness: f32,
    /// Unreal's specular (0.5 the usual: F0 4 %).
    pub specular: f32,
    /// The ripples' normal map (pack entry; red and green its slopes).
    pub ripples: String,
    /// The ripples' tile near and far (metres), where far starts and the distance it comes
    /// in over.
    pub ripple_near: f32,
    pub ripple_far: f32,
    pub ripple_far_start: f32,
    pub ripple_far_length: f32,
    /// The ripples' strength near the eye, the distant normal's strength at Fresnel 0 and 1,
    /// and that Fresnel's power.
    pub ripple_strength: f32,
    pub distant_strength: [f32; 2],
    pub distant_power: f32,
    /// The ripples' scroll (tiles a second / 10).
    pub ripple_speed: f32,
    /// The normals' bend towards the view's forward axis.
    pub bend: f32,
}

/// A flat piece lying on the water's surface (D164): a lily pad, a floating leaf. It
/// rides the swells where it lies and is lit as a surface there; render only.
#[derive(Debug, Clone, PartialEq)]
pub struct WaterDecal {
    /// Pack texture entry: straight colour, its coverage in alpha.
    pub image: String,
    /// Its middle, world units.
    pub x: f32,
    pub z: f32,
    /// Radians, as a placed model's yaw.
    pub yaw: f32,
    /// Metres across.
    pub size: f32,
}

impl WaterDesc {
    /// Still water of the biome's profile everywhere.
    pub fn still(profile: WaterProfile, span: u32) -> Self {
        Self {
            profiles: vec![profile],
            flow: vec![[128, 128, 0, 0]; (span * span) as usize],
            decals: Vec::new(),
            unreal: None,
        }
    }

    pub fn validate(&self, terrain: &TerrainDesc) -> Result<(), String> {
        if self.profiles.is_empty() || self.profiles.len() > MAX_PROFILES {
            return Err(format!(
                "water needs 1–{MAX_PROFILES} profiles, got {}",
                self.profiles.len()
            ));
        }
        if self.flow.len() != (terrain.span * terrain.span) as usize {
            return Err("the water flow grid does not match the terrain".into());
        }
        if let Some(cell) = self
            .flow
            .iter()
            .position(|f| usize::from(f[3]) >= self.profiles.len())
        {
            return Err(format!("water cell {cell} names a missing profile"));
        }
        for (i, p) in self.profiles.iter().enumerate() {
            let w = &p.waves;
            if !(p.clarity > 0.0 && w.length > 0.0 && w.depth_end > w.depth_start) {
                return Err(format!(
                    "water profile {i}: clarity and wave length must be positive and the wave depths ordered"
                ));
            }
        }
        Ok(())
    }
}

/// Rows per profile, as `WaterProfile` in `frame.wgsl` reads them.
pub const PROFILE_ROWS: usize = 13;

/// A profile's rows, as `WaterProfile` in `frame.wgsl` reads them.
pub fn profile_rows(p: &WaterProfile) -> [[f32; 4]; PROFILE_ROWS] {
    let w = &p.waves;
    let sky = p.sky.unwrap_or_default();
    let own_sky = if p.sky.is_some() { 1.0 } else { 0.0 };
    [
        [p.shallow[0], p.shallow[1], p.shallow[2], p.clarity],
        [p.deep[0], p.deep[1], p.deep[2], p.reflection_strength],
        [
            p.ripple_scale,
            p.ripple_strength,
            p.caustic_strength,
            p.foam_strength,
        ],
        [p.cloud_strength, p.flow_speed, p.glint, p.wind],
        [w.height, w.length, w.speed, w.depth_end],
        [
            w.depth_start,
            w.shallow_strength,
            w.shore_width,
            w.crest_strength,
        ],
        [p.ice.width, p.ice.floes, p.ice.cracks, 0.0],
        [p.ice.color[0], p.ice.color[1], p.ice.color[2], 0.0],
        [sky.zenith[0], sky.zenith[1], sky.zenith[2], sky.clouds],
        [sky.horizon[0], sky.horizon[1], sky.horizon[2], own_sky],
        [p.bank[0], p.bank[1], p.bank[2], p.patches],
        [p.foam[0], p.foam[1], p.foam[2], p.motes],
        match p.caustic_color {
            Some(c) => [c[0], c[1], c[2], 1.0],
            None => [0.0; 4],
        },
    ]
}

/// Water within this height above the ground still counts as water (old 0.15).
pub const WET_MARGIN: f32 = 0.15;

/// The drawn cells, chunk by chunk: index ranges into one buffer of absolute vertex
/// indices (two triangles per wet cell), and each chunk's height range.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WaterMesh {
    pub indices: Vec<u32>,
    /// Per chunk (row-major, `chunks²`): first index and count.
    pub ranges: Vec<(u32, u32)>,
    /// Per chunk: lowest and highest water level of its wet cells.
    pub levels: Vec<[f32; 2]>,
    pub chunks: u32,
}

impl WaterMesh {
    /// Cells the old water drew: wet at the centre (bilinear ground and water) or at any
    /// corner, over the terrain's own water heights.
    pub fn build(terrain: &TerrainDesc) -> Self {
        Self::build_on(terrain, &terrain.water)
    }

    /// The cells to draw over the surface `levels` (per vertex; [`medium::NO_WATER`]
    /// where there is none): wet at the centre or at a corner, and with a level at every
    /// corner, so a cell's surface lies flat on the water's plane and never dives to a
    /// dry vertex's height (the glass sheets once seen along banks and walls).
    pub fn build_on(terrain: &TerrainDesc, levels: &[f32]) -> Self {
        let span = terrain.span as usize;
        let w = span + 1;
        let chunks = terrain.span / CHUNK;
        let wet_vertex = |i: usize| terrain.heights[i] <= levels[i] + WET_MARGIN;
        let has_level = |i: usize| levels[i] > medium::NO_WATER * 0.5;
        let mut mesh = Self {
            chunks,
            ..Default::default()
        };
        for cz in 0..chunks as usize {
            for cx in 0..chunks as usize {
                let start = mesh.indices.len() as u32;
                let mut range = [f32::MAX, f32::MIN];
                for z in cz * CHUNK as usize..(cz + 1) * CHUNK as usize {
                    for x in cx * CHUNK as usize..(cx + 1) * CHUNK as usize {
                        let a = z * w + x;
                        let corners = [a, a + 1, a + w, a + w + 1];
                        let centre_ground =
                            corners.iter().map(|&i| terrain.heights[i]).sum::<f32>() / 4.0;
                        if !corners.iter().all(|&i| has_level(i)) {
                            continue;
                        }
                        let centre_water = corners.iter().map(|&i| levels[i]).sum::<f32>() / 4.0;
                        let wet = centre_ground <= centre_water + WET_MARGIN
                            || corners.iter().any(|&i| wet_vertex(i));
                        if !wet {
                            continue;
                        }
                        for &i in &corners {
                            range[0] = range[0].min(levels[i]);
                            range[1] = range[1].max(levels[i]);
                        }
                        let [a, b, c, d] = corners.map(|i| i as u32);
                        mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
                    }
                }
                mesh.ranges.push((start, mesh.indices.len() as u32 - start));
                mesh.levels.push(range);
            }
        }
        mesh
    }

    /// Wet cells drawn.
    pub fn cells(&self) -> usize {
        self.indices.len() / 6
    }

    /// Index ranges to draw for the chunks `visible` says are in view, merged where
    /// they are contiguous.
    pub fn draw_ranges(&self, mut visible: impl FnMut(usize) -> bool, out: &mut Vec<(u32, u32)>) {
        out.clear();
        for (c, &(start, count)) in self.ranges.iter().enumerate() {
            if count == 0 || !visible(c) {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.0 + last.1 == start => last.1 += count,
                _ => out.push((start, count)),
            }
        }
    }
}

/// Per-vertex surface level and depth above the bed (negative where dry): the water's
/// plane from `medium`, reaching under the banks and walls round it, else the terrain's
/// own water height.
pub fn vertex_fields(
    terrain: &TerrainDesc,
    medium: Option<&medium::WaterMedium>,
) -> (Vec<f32>, Vec<f32>) {
    let levels: Vec<f32> = match medium {
        Some(m) => m.texels.iter().map(|t| t[0]).collect(),
        None => terrain.water.clone(),
    };
    let depth = levels
        .iter()
        .zip(&terrain.heights)
        .map(|(w, h)| w - h)
        .collect();
    (levels, depth)
}

/// Texels per side of the small waves' slope field.
pub const WAVES_SIZE: u32 = 128;

/// The small waves' surface slopes over one tile that repeats seamlessly: a sum of
/// travelling-wave crests of many lengths and directions (whole cycles per tile, so it
/// tiles), longer waves taller, mostly across one axis. RG8 snorm texels (x and z slope,
/// the steepest at ±1), every mip level down to 1², largest first; the shader scales
/// them by the profile's ripple strength.
pub fn wave_slopes() -> Vec<Vec<[i8; 2]>> {
    let n = WAVES_SIZE as usize;
    // A fixed LCG: the same field every run.
    let mut state = 0x2545_f491_u32;
    let mut next = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state >> 8) / f64::from(1u32 << 24)
    };
    let mut waves = Vec::new();
    while waves.len() < 56 {
        let kx = (next() * 41.0) as i32 - 20;
        let kz = (next() * 41.0) as i32 - 20;
        let k = f64::from(kx * kx + kz * kz).sqrt();
        if !(2.0..=20.0).contains(&k) {
            continue;
        }
        // Most waves run across the x axis; turned copies make the second scale.
        let lean = (f64::from(kx) / k).abs();
        let amplitude = k.powf(-1.5) * (0.35 + 0.65 * lean);
        waves.push((
            f64::from(kx),
            f64::from(kz),
            amplitude,
            next() * std::f64::consts::TAU,
        ));
    }
    let mut slopes = vec![[0.0f64; 2]; n * n];
    let mut most = 0.0f64;
    for (i, s) in slopes.iter_mut().enumerate() {
        let (u, v) = ((i % n) as f64 / n as f64, (i / n) as f64 / n as f64);
        for &(kx, kz, a, phase) in &waves {
            let arg = std::f64::consts::TAU * (kx * u + kz * v) + phase;
            // Rounded troughs and sharper crests: the slope of sin + 0.25 sin(2x).
            let d = a * std::f64::consts::TAU * (arg.cos() + 0.5 * (2.0 * arg).cos());
            s[0] += d * kx;
            s[1] += d * kz;
        }
        most = most.max(s[0].abs()).max(s[1].abs());
    }
    let mut level: Vec<[f32; 2]> = slopes
        .iter()
        .map(|s| [(s[0] / most) as f32, (s[1] / most) as f32])
        .collect();
    let quantise = |l: &[[f32; 2]]| -> Vec<[i8; 2]> {
        l.iter()
            .map(|s| s.map(|v| (v.clamp(-1.0, 1.0) * 127.0).round() as i8))
            .collect()
    };
    let mut mips = vec![quantise(&level)];
    let mut side = n;
    while side > 1 {
        let half = side / 2;
        let mut down = vec![[0.0f32; 2]; half * half];
        for z in 0..half {
            for x in 0..half {
                let at = |dx: usize, dz: usize| level[(2 * z + dz) * side + 2 * x + dx];
                let sum = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                down[z * half + x] = [
                    sum.iter().map(|s| s[0]).sum::<f32>() / 4.0,
                    sum.iter().map(|s| s[1]).sum::<f32>() / 4.0,
                ];
            }
        }
        level = down;
        side = half;
        mips.push(quantise(&level));
    }
    mips
}

/// The 256² hash lattice of the water noise: R = hash(i), G = hash(i + 31.7) (old
/// `waterHash`, `fract(sin(dot(p, (127.1, 311.7))) · 43758.5453)`), as RG8.
pub fn hash_lattice() -> Vec<u8> {
    let hash = |x: f64, y: f64| ((x * 127.1 + y * 311.7).sin() * 43758.5453).rem_euclid(1.0);
    let mut out = Vec::with_capacity(256 * 256 * 2);
    for y in 0..256 {
        for x in 0..256 {
            let (x, y) = (f64::from(x), f64::from(y));
            out.push((hash(x, y) * 255.0).round() as u8);
            out.push((hash(x + 31.7, y + 31.7) * 255.0).round() as u8);
        }
    }
    out
}

/// Half-precision bits of `v` (round to nearest even; no denormal output below 2⁻¹⁴).
pub fn f16_bits(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mantissa = bits & 0x7f_ffff;
    if exponent <= 0 {
        return sign;
    }
    if exponent >= 31 {
        return sign | 0x7c00;
    }
    let mut half = (exponent as u32) << 10 | (mantissa >> 13);
    let rest = mantissa & 0x1fff;
    if rest > 0x1000 || (rest == 0x1000 && half & 1 == 1) {
        half += 1;
    }
    sign | half as u16
}

impl ripples::WaterField for TerrainDesc {
    /// Bilinear water surface (old `cellWaterAt`).
    fn water(&self, x: f32, z: f32) -> f32 {
        let fx = (x - self.origin).clamp(0.0, self.span as f32);
        let fz = (z - self.origin).clamp(0.0, self.span as f32);
        let (x0, z0) = (fx.floor(), fz.floor());
        let (tx, tz) = (fx - x0, fz - z0);
        let last = self.span as usize;
        let (x0, z0) = (x0 as usize, z0 as usize);
        let (x1, z1) = ((x0 + 1).min(last), (z0 + 1).min(last));
        let w = self.vertices() as usize;
        let at = |x: usize, z: usize| self.water[z * w + x];
        (at(x0, z0) * (1.0 - tx) + at(x1, z0) * tx) * (1.0 - tz)
            + (at(x0, z1) * (1.0 - tx) + at(x1, z1) * tx) * tz
    }

    /// The ground; the terrain knows no other surfaces.
    fn walk(&self, x: f32, z: f32, _surface: u32) -> f32 {
        self.sample(x, z)
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;
    use crate::terrain::{LayerKind, TerrainLayer, TextureGrid};

    /// A dry, flat terrain of `span` cells, vertex 0 at the origin.
    pub fn flat(span: u32) -> TerrainDesc {
        let w = (span + 1) as usize;
        TerrainDesc {
            span,
            origin: 0.0,
            water: vec![-1.0; w * w],
            heights: vec![0.0; w * w],
            layers: vec![TerrainLayer {
                kind: LayerKind::Base { tiling: 1.0 },
                albedo: String::new(),
                normal: String::new(),
                occlusion: None,
                tint: [1.0; 3],
                painted: false,
                mask: vec![255; w * w],
                cells: Vec::new(),
                edges: None,
            }],
            grid: TextureGrid {
                start: [-16.5, -16.5],
                cell_size: 4.0,
                cells: [17, 17],
            },
            surroundings: None,
            shade: None,
            overlay: None,
            abyss: None,
            caps: None,
            rocks: None,
            grass: None,
        }
    }

    pub fn profile() -> WaterProfile {
        WaterProfile {
            shallow: [0.1, 0.2, 0.2],
            deep: [0.0, 0.05, 0.1],
            clarity: 0.85,
            ripple_scale: 0.15,
            ripple_strength: 0.055,
            foam_strength: 0.02,
            reflection_strength: 0.5,
            caustic_strength: 0.18,
            caustic_color: None,
            cloud_strength: 0.03,
            flow_speed: 1.0,
            glint: 0.0,
            ice: Default::default(),
            waves: DEFAULT_WAVES,
            sky: None,
            bank: DEFAULT_BANK,
            foam: DEFAULT_FOAM,
            motes: 0.0,
            patches: 0.0,
            wind: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::profile;
    use super::*;

    /// A 64-cell terrain: a lake (bed −1, water 0) in the west half, dry land at 1 in
    /// the east half.
    fn terrain() -> TerrainDesc {
        let mut t = tests_support::flat(64);
        let w = 65;
        t.origin = -16.0;
        t.water = vec![0.0; w * w];
        t.heights = vec![1.0; w * w];
        for z in 0..w {
            for x in 0..=20 {
                t.heights[z * w + x] = -1.0;
            }
        }
        t
    }

    #[test]
    fn the_mesh_covers_wet_cells_and_the_shore_row() {
        let t = terrain();
        let mesh = WaterMesh::build(&t);
        assert_eq!(mesh.chunks, 2);
        // Columns 0–19 are wet everywhere; column 20 has wet west corners (the shore
        // row); column 21 and beyond are dry.
        assert_eq!(mesh.cells(), 21 * 64);
        let w = t.vertices();
        assert!(mesh.indices.iter().all(|&i| i % w <= 21));
        // Only the western chunks have water.
        assert_eq!(mesh.ranges[1].1, 0);
        assert_eq!(mesh.ranges[3].1, 0);
        assert_eq!(mesh.levels[0], [0.0, 0.0]);
        // Contiguous visible chunks merge into one draw; hidden ones split it.
        let mut out = Vec::new();
        mesh.draw_ranges(|_| true, &mut out);
        assert_eq!(out, vec![(0, mesh.indices.len() as u32)]);
        mesh.draw_ranges(|c| c != 0, &mut out);
        assert_eq!(out, vec![mesh.ranges[2]]);
    }

    #[test]
    fn descriptions_are_checked_against_the_terrain() {
        let t = terrain();
        let mut water = WaterDesc::still(profile(), t.span);
        assert!(water.validate(&t).is_ok());
        water.flow[5][3] = 1;
        assert!(water.validate(&t).is_err());
        water.profiles.push(profile());
        assert!(water.validate(&t).is_ok());
        water.flow.pop();
        assert!(water.validate(&t).is_err());
        let mut bad = WaterDesc::still(profile(), t.span);
        bad.profiles[0].waves.depth_end = 0.1;
        assert!(bad.validate(&t).is_err());
    }

    #[test]
    fn the_water_config_is_checked() {
        let parse = |text: &str| serde_json::from_str::<WaterConfig>(text);
        let good = parse(
            r#"{ "reflection": { "asset": "r", "size": 64, "levels": 7 }, "caustics": "c" }"#,
        )
        .unwrap();
        assert!(good.validate().is_ok());
        assert_eq!(good.textures().reflection.unwrap().entry, "r/data.bin");
        let mut bad = good.clone();
        bad.reflection.levels = 8;
        assert!(bad.validate().is_err());
        bad.reflection = ReflectionConfig {
            asset: "r".into(),
            size: 48,
            levels: 1,
        };
        assert!(bad.validate().is_err());
        assert!(parse(r#"{ "reflection": { "asset": "r", "size": 64, "levels": 7 }, "caustics": "c", "x": 1 }"#).is_err());
    }

    #[test]
    fn the_wave_field_tiles_and_has_every_mip() {
        let mips = wave_slopes();
        assert_eq!(mips.len(), WAVES_SIZE.trailing_zeros() as usize + 1);
        let n = WAVES_SIZE as usize;
        let top = &mips[0];
        assert_eq!(top.len(), n * n);
        assert!(top.iter().any(|s| s[0].abs() == 127 || s[1].abs() == 127));
        // Across the seam the field changes no more than between any two neighbours.
        let step = |a: [i8; 2], b: [i8; 2]| (i32::from(a[0]) - i32::from(b[0])).abs();
        let inside = (0..n * n)
            .filter(|i| i % n + 1 < n)
            .map(|i| step(top[i + 1], top[i]))
            .max()
            .unwrap();
        let seam = (0..n)
            .map(|z| step(top[z * n], top[z * n + n - 1]))
            .max()
            .unwrap();
        assert!(seam <= inside, "seam {seam}, inside {inside}");
        assert_eq!(mips.last().unwrap().len(), 1);
    }

    #[test]
    fn half_floats_round_trip() {
        for (v, bits) in [
            (0.0f32, 0u16),
            (1.0, 0x3c00),
            (-2.0, 0xc000),
            (0.5, 0x3800),
            (65504.0, 0x7bff),
        ] {
            assert_eq!(f16_bits(v), bits, "{v}");
        }
        // 1 + 2⁻¹¹ is exactly between two halves and rounds to even.
        assert_eq!(f16_bits(1.0 + 2f32.powi(-11)), 0x3c00);
        assert_eq!(f16_bits(1.0 + 3.0 * 2f32.powi(-11)), 0x3c02);
    }

    #[test]
    fn the_terrain_answers_water_queries() {
        use ripples::WaterField;
        let t = terrain();
        assert_eq!(t.water(0.0, 0.0), 0.0);
        assert_eq!(t.walk(-10.0, 5.0, 0), -1.0);
        assert_eq!(t.walk(40.0, 5.0, 3), 1.0);
        let lattice = hash_lattice();
        assert_eq!(lattice.len(), 256 * 256 * 2);
        assert!(lattice.iter().any(|&v| v > 200) && lattice.iter().any(|&v| v < 50));
    }
}
