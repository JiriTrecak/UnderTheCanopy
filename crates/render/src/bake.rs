//! The quick light bake (D186): what Unreal's bake gives a map, made on the GPU when a map
//! loads (and in the editor after an edit). The static scene (the ground, the placed models,
//! the cliffs and their rocks; never units) is drawn as depth from [`SKY_DIRECTIONS`] sky
//! directions with the sun's shadow machinery, and every ground texel and every probe
//! counts the sky it sees along them: its sky visibility and bent normal, independent of the
//! sky's colour, so atmosphere edits stay live.
//!
//! The runtime reads two fixed formats, which a fuller baker may fill later without changing
//! the game or the editor:
//! - [`GroundLight`]: the ground's light texture, a texel every [`GROUND_TEXEL`] metres over
//!   the ground (the bounce, the sky's visibility, its bent normal and the height the texel
//!   was baked at), read by the ground as a lightmap (`lighting.wgsl` `with_ground_light`);
//! - the probe volume ([`VolumeFile`] and its four slabs of half floats, as the landscape's
//!   imported volume): a probe every [`PROBE_STEP`] metres, its bounce as linear spherical
//!   harmonics (L1) per colour, its sky visibility and bent normal, read by units, buildings
//!   and every placed model (and by the ground where no ground texel fits, its walls).
//!
//! Per-mesh lightmaps are not made: a placed model with a lightmap of its own (imported)
//! keeps the slot (`StaticInstance::baked`).

use crate::landscape::VolumeFile;
use anyhow::{Result, bail};
use glam::{Mat4, Vec3, Vec4};

/// Sky directions the scene is drawn from: cosine-weighted over the upper hemisphere.
pub const SKY_DIRECTIONS: usize = 128;
/// Metres between the ground light's texels, and most texels along a side (a larger map's
/// are coarser).
pub const GROUND_TEXEL: f32 = 0.5;
const GROUND_MAX: f32 = 1024.0;
/// Metres between probes, along every axis, and most probes along a side.
pub const PROBE_STEP: f32 = 2.0;
const PROBES_MAX: f32 = 192.0;
/// Probes kept under the lowest ground and over the highest.
const PROBES_BELOW: f32 = 2.0;
const PROBES_ABOVE: f32 = 12.0;
/// Directions drawn before their maps are read (one depth layer each).
pub(crate) const BATCH: usize = 8;
/// The depth maps' texel on the ground at most (metres), and their largest side.
const MAP_TEXEL: f32 = 0.3;
const MAP_MAX: u32 = 2048;
/// How far a ground texel's test point is lifted off its surface (metres), along its
/// normal and towards the direction looked along: clear of its own depth texel.
const NORMAL_OFFSET: f32 = 0.3;
const TOWARDS_OFFSET: f32 = 0.1;
/// Room left in the depth maps over the ground and the models on it (metres).
const HEADROOM: f32 = 120.0;
/// The bake's format in the cache ([`LightBake::to_bytes`]).
const MAGIC: &[u8; 4] = b"CLB1";
const VERSION: u32 = 1;

/// The ground a bake lights: its heights, as drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum GroundSource {
    /// The block terrain: a height per vertex, `(span + 1)²`, one metre apart from `origin`
    /// (x and z alike), row index z.
    Terrain {
        origin: f32,
        span: u32,
        heights: Vec<f32>,
    },
    /// A landscape: `size` samples (x, z) `spacing` apart from `origin`, row by row along x.
    Landscape {
        origin: [f32; 2],
        spacing: f32,
        size: [u32; 2],
        heights: Vec<f32>,
    },
}

impl GroundSource {
    /// The ground's low and high corners (x, z).
    pub fn extent(&self) -> ([f32; 2], [f32; 2]) {
        match self {
            Self::Terrain { origin, span, .. } => (
                [*origin; 2],
                [*origin + *span as f32, *origin + *span as f32],
            ),
            Self::Landscape {
                origin,
                spacing,
                size,
                ..
            } => (
                *origin,
                [
                    origin[0] + (size[0].max(2) - 1) as f32 * spacing,
                    origin[1] + (size[1].max(2) - 1) as f32 * spacing,
                ],
            ),
        }
    }

    /// The lowest and highest ground.
    pub fn range(&self) -> (f32, f32) {
        let heights = match self {
            Self::Terrain { heights, .. } | Self::Landscape { heights, .. } => heights,
        };
        heights
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), &h| (lo.min(h), hi.max(h)))
    }

    /// The ground's height at world (x, z), bilinear between its samples.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let (origin, spacing, nx, nz, heights) = match self {
            Self::Terrain {
                origin,
                span,
                heights,
            } => ([*origin; 2], 1.0, *span + 1, *span + 1, heights),
            Self::Landscape {
                origin,
                spacing,
                size,
                heights,
            } => (*origin, *spacing, size[0], size[1], heights),
        };
        if heights.is_empty() || nx == 0 || nz == 0 {
            return 0.0;
        }
        let fx = ((x - origin[0]) / spacing).clamp(0.0, (nx - 1) as f32);
        let fz = ((z - origin[1]) / spacing).clamp(0.0, (nz - 1) as f32);
        let (x0, z0) = (fx.floor() as u32, fz.floor() as u32);
        let (x1, z1) = ((x0 + 1).min(nx - 1), (z0 + 1).min(nz - 1));
        let (tx, tz) = (fx - x0 as f32, fz - z0 as f32);
        let at = |x: u32, z: u32| heights[(z * nx + x) as usize];
        let a = at(x0, z0) + (at(x1, z0) - at(x0, z0)) * tx;
        let b = at(x0, z1) + (at(x1, z1) - at(x0, z1)) * tx;
        a + (b - a) * tz
    }

    /// The ground's normal at (x, z): per axis the gentler of the two one-sided slopes over
    /// half a `texel`, so a texel beside a wall keeps the ground's own slope.
    fn normal(&self, x: f32, z: f32, texel: f32) -> Vec3 {
        let e = texel * 0.5;
        let h = self.height(x, z);
        let gentler = |a: f32, b: f32| if a.abs() < b.abs() { a } else { b };
        let sx = gentler(self.height(x + e, z) - h, h - self.height(x - e, z)) / e;
        let sz = gentler(self.height(x, z + e) - h, h - self.height(x, z - e)) / e;
        Vec3::new(-sx, 1.0, -sz).normalize()
    }
}

/// The ground's light texture (D186): `size` texels (x, z) of [`GROUND_TEXEL`] from `origin`
/// (the low corner of texel 0), each eight half floats: the bounce's light (r, g, b: the
/// light a lightmap holds, the surface's albedo times it is what it sends back) and the
/// sky's visibility (0–1); the sky's bent normal (x, y, z, unit) and the height the texel was
/// baked at (a fragment far from it is not this ground: a wall, a cliff's foot).
#[derive(Debug, Clone, PartialEq)]
pub struct GroundLight {
    pub origin: [f32; 2],
    pub texel: f32,
    pub size: [u32; 2],
    pub texels: Vec<[u16; 8]>,
}

/// One bake: the ground's light texture and the probe volume.
#[derive(Debug, Clone, PartialEq)]
pub struct LightBake {
    pub ground: GroundLight,
    pub volume: VolumeFile,
    /// The volume's four slabs ([`VolumeFile`]).
    pub volume_data: Vec<u8>,
}

impl LightBake {
    /// The bake as the cache keeps it (little-endian).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out =
            Vec::with_capacity(64 + self.ground.texels.len() * 16 + self.volume_data.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        let g = &self.ground;
        for v in [g.origin[0], g.origin[1], g.texel] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in g.size {
            out.extend_from_slice(&v.to_le_bytes());
        }
        let v = &self.volume;
        for f in [v.origin[0], v.origin[1], v.origin[2], v.step] {
            out.extend_from_slice(&f.to_le_bytes());
        }
        for n in v.size {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out.extend(g.texels.iter().flatten().flat_map(|h| h.to_le_bytes()));
        out.extend_from_slice(&self.volume_data);
        out
    }

    /// A bake [`Self::to_bytes`] wrote.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let word = |i: usize| -> Result<[u8; 4]> {
            bytes
                .get(i * 4..i * 4 + 4)
                .and_then(|b| b.try_into().ok())
                .ok_or_else(|| anyhow::anyhow!("light bake: truncated"))
        };
        if word(0)? != *MAGIC || u32::from_le_bytes(word(1)?) != VERSION {
            bail!("light bake: another format");
        }
        let f = |i| word(i).map(f32::from_le_bytes);
        let u = |i| word(i).map(u32::from_le_bytes);
        let (origin, texel, size) = ([f(2)?, f(3)?], f(4)?, [u(5)?, u(6)?]);
        let volume = VolumeFile {
            origin: [f(7)?, f(8)?, f(9)?],
            step: f(10)?,
            size: [u(11)?, u(12)?, u(13)?],
        };
        let texels = size[0] as usize * size[1] as usize;
        let voxels = volume.size.iter().map(|&n| n as usize).product::<usize>();
        let start = 14 * 4;
        let ground_end = start + texels * 16;
        if bytes.len() != ground_end + voxels * 32 {
            bail!("light bake: {} bytes, not the size it names", bytes.len());
        }
        let texels = bytes[start..ground_end]
            .chunks_exact(16)
            .map(|t| std::array::from_fn(|i| u16::from_le_bytes([t[2 * i], t[2 * i + 1]])))
            .collect();
        Ok(Self {
            ground: GroundLight {
                origin,
                texel,
                size,
                texels,
            },
            volume,
            volume_data: bytes[ground_end..].to_vec(),
        })
    }

    /// The ground light's sky visibility per texel (row index z), for measuring.
    pub fn ground_sky(&self) -> Vec<f32> {
        self.ground.texels.iter().map(|t| f16_value(t[3])).collect()
    }
}

/// What a world's bake depends on, as one number (FNV-1a over its static scene: the ground,
/// the placed models, the cliffs and their rock, the shadow ceiling, the bake's version):
/// equal keys bake alike, so a cache keeps bakes by it.
pub fn bake_key(world: &crate::World, shadow_ceiling: f32) -> u64 {
    let _span = tracing::info_span!("light_bake_key").entered();
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    h.write(MAGIC);
    h.write(&VERSION.to_le_bytes());
    h.floats(&[shadow_ceiling]);
    h.floats(&[SKY_DIRECTIONS as f32, GROUND_TEXEL, PROBE_STEP]);
    if let Some(l) = &world.landscape {
        h.floats(&[l.origin[0], l.origin[1], l.spacing]);
        h.write(&l.size[0].to_le_bytes());
        h.floats(&l.heights);
    } else if let Some(t) = &world.terrain {
        h.floats(&[t.origin]);
        h.write(&t.span.to_le_bytes());
        h.floats(&t.heights);
        if let Some(lit) = &t.lit {
            h.floats(lit);
        }
        if let Some(rocks) = &t.rocks {
            h.write(format!("{rocks:?}").as_bytes());
        }
    }
    for s in &world.statics {
        h.write(s.model.as_bytes());
        h.floats(&s.transform.to_cols_array());
    }
    if let Some(d) = &world.dressing {
        for c in &d.cliffs {
            h.write(bytemuck::cast_slice(&c.vertices));
            h.write(bytemuck::cast_slice(&c.indices));
        }
    }
    h.0
}

/// A 64-bit FNV-1a hash (stable across builds, unlike the standard library's).
struct Fnv(u64);

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn floats(&mut self, values: &[f32]) {
        self.write(bytemuck::cast_slice(values));
    }
}

/// A half float's value.
pub fn f16_value(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let mantissa = f32::from(bits & 0x3ff);
    sign * match exponent {
        0 => mantissa * 2f32.powi(-24),
        31 => f32::INFINITY,
        e => (1.0 + mantissa / 1024.0) * 2f32.powi(e - 15),
    }
}

/// The sky directions (unit, y up): cosine-weighted over the upper hemisphere, a Vogel
/// spiral (the golden angle between neighbours), so each stands for an equal share of a
/// level surface's sky. Deterministic.
pub fn sky_directions(count: usize) -> Vec<Vec3> {
    let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    (0..count)
        .map(|k| {
            let u = (k as f32 + 0.5) / count as f32;
            let (radius, up) = (u.sqrt(), (1.0 - u).sqrt());
            let turn = k as f32 * golden;
            Vec3::new(radius * turn.cos(), up, radius * turn.sin())
        })
        .collect()
}

/// An orthographic view along `-towards` over a box, its depth 0 on the sky's side: the
/// box's corners fit it, square, with `side` texels across.
fn view_along(towards: Vec3, lo: Vec3, hi: Vec3) -> (Mat4, f32) {
    let up = if towards.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let light = Mat4::look_at_rh(towards, Vec3::ZERO, up);
    let (mut a, mut b) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for i in 0..8 {
        let corner = Vec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        );
        let q = light.transform_point3(corner);
        a = a.min(q);
        b = b.max(q);
    }
    let side = (b.x - a.x).max(b.y - a.y) + 2.0;
    let (cx, cy) = ((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    let projection = Mat4::orthographic_rh(
        cx - side * 0.5,
        cx + side * 0.5,
        cy - side * 0.5,
        cy + side * 0.5,
        -(b.z + 1.0),
        -(a.z - 1.0),
    );
    (projection * light, side)
}

/// Planes that keep everything (n·p + d ≥ 0 inside).
pub(crate) const ALL_PLANES: [Vec4; 6] = [Vec4::W; 6];

/// A caster cull that keeps every caster: with no depth row, nothing is swept out of view.
pub(crate) fn all_casters() -> crate::shadow::CasterCull {
    crate::shadow::CasterCull {
        planes: [Vec4::W; 5],
        sweep: Vec4::new(0.0, 1.0, 0.0, 0.0),
        depth: Vec4::ZERO,
        floor: f32::MIN,
    }
}

/// What a bake draws and reads: its directions and their views, the ground's texels and the
/// probes.
pub(crate) struct Plan {
    pub directions: Vec<Vec3>,
    pub views: Vec<Mat4>,
    /// Depth maps' texels per side.
    pub resolution: u32,
    /// The world's box the views cover.
    pub lo: Vec3,
    pub hi: Vec3,
    /// Per ground texel: its position (w 1) and normal.
    pub ground: Vec<[f32; 4]>,
    pub ground_origin: [f32; 2],
    pub ground_texel: f32,
    pub ground_size: [u32; 2],
    pub volume: VolumeFile,
    /// The ground under each probe column (x, z), row index z.
    pub column_ground: Vec<f32>,
    /// The bounce's views: the scene from straight above (its texels per side, the height at
    /// its depth 0 and 1) and along the sun; the sun's direction and irradiance.
    pub zenith: Mat4,
    pub zenith_size: u32,
    pub zenith_y: [f32; 2],
    pub sun_view: Mat4,
    pub to_sun: Vec3,
    pub sun: Vec3,
}

impl Plan {
    /// The bake of `source` under a sun shining from `to_sun` with irradiance `sun` (lux).
    pub fn new(source: &GroundSource, to_sun: Vec3, sun: Vec3) -> Self {
        let (lo2, hi2) = source.extent();
        let (low, high) = source.range();
        let lo = Vec3::new(lo2[0], low - 1.0, lo2[1]);
        let hi = Vec3::new(hi2[0], high + HEADROOM, hi2[1]);
        let directions = sky_directions(SKY_DIRECTIONS);
        let mut widest = 0.0f32;
        let views = directions
            .iter()
            .map(|&d| {
                let (view, side) = view_along(d, lo, hi);
                widest = widest.max(side);
                view
            })
            .collect();
        let resolution = ((widest / MAP_TEXEL).ceil() as u32).clamp(256, MAP_MAX);
        // the ground's texels (coarser on the largest maps, so they fit the volume buffer)
        let widest_ground = (hi2[0] - lo2[0]).max(hi2[1] - lo2[1]);
        let texel = GROUND_TEXEL.max(widest_ground / GROUND_MAX);
        let gx = ((hi2[0] - lo2[0]) / texel).ceil().max(1.0) as u32;
        let gz = ((hi2[1] - lo2[1]) / texel).ceil().max(1.0) as u32;
        let mut ground = Vec::with_capacity(2 * (gx * gz) as usize);
        for j in 0..gz {
            for i in 0..gx {
                let x = lo2[0] + (i as f32 + 0.5) * texel;
                let z = lo2[1] + (j as f32 + 0.5) * texel;
                let n = source.normal(x, z, texel);
                ground.push([x, source.height(x, z), z, 1.0]);
                ground.push([n.x, n.y, n.z, 0.0]);
            }
        }
        // the probes
        let step = PROBE_STEP.max(widest_ground / PROBES_MAX);
        let y0 = low - PROBES_BELOW;
        let px = ((hi2[0] - lo2[0]) / step).ceil().max(1.0) as u32;
        let pz = ((hi2[1] - lo2[1]) / step).ceil().max(1.0) as u32;
        let py = ((high + PROBES_ABOVE - y0) / step).ceil().max(1.0) as u32;
        let volume = VolumeFile {
            origin: [lo2[0], y0, lo2[1]],
            step,
            size: [px, py, pz],
        };
        let mut column_ground = Vec::with_capacity((px * pz) as usize);
        for k in 0..pz {
            for i in 0..px {
                let x = lo2[0] + (i as f32 + 0.5) * step;
                let z = lo2[1] + (k as f32 + 0.5) * step;
                // the highest ground within the probe's cell: a probe under it is in the ground
                let r = step * 0.5;
                let h = [(0.0, 0.0), (-r, -r), (r, -r), (-r, r), (r, r)]
                    .iter()
                    .map(|(dx, dz)| source.height(x + dx, z + dz))
                    .fold(f32::MIN, f32::max);
                column_ground.push(h);
            }
        }
        // The bounce's top surface from straight above, a texel every half metre (as the
        // ground's, coarser on the largest maps), and the scene along the sun.
        let (zenith, zenith_side) = view_along(Vec3::Y, lo, hi);
        let zenith_size = ((zenith_side / texel).ceil() as u32).clamp(64, MAP_MAX);
        let height_at = |depth: f32| {
            // the view from above is orthographic: its depth runs linearly with height
            let (a, b) = (
                zenith.project_point3(Vec3::new(lo.x, lo.y, lo.z)).z,
                zenith.project_point3(Vec3::new(lo.x, hi.y, lo.z)).z,
            );
            lo.y + (depth - a) / (b - a) * (hi.y - lo.y)
        };
        let to_sun = to_sun.try_normalize().unwrap_or(Vec3::Y);
        let sun_view = view_along(if to_sun.y > 0.0 { to_sun } else { Vec3::Y }, lo, hi).0;
        Self {
            directions,
            views,
            resolution,
            lo,
            hi,
            ground,
            ground_origin: lo2,
            ground_texel: texel,
            ground_size: [gx, gz],
            volume,
            column_ground,
            zenith,
            zenith_size,
            zenith_y: [height_at(0.0), height_at(1.0)],
            sun_view,
            to_sun,
            sun: if to_sun.y > 0.0 { sun } else { Vec3::ZERO },
        }
    }

    pub fn ground_texels(&self) -> usize {
        self.ground.len() / 2
    }

    pub fn probes(&self) -> usize {
        self.volume.size.iter().map(|&n| n as usize).product()
    }

    /// The batches of directions: their first and how many.
    pub fn batches(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (0..self.directions.len())
            .step_by(BATCH)
            .map(|first| (first, BATCH.min(self.directions.len() - first)))
    }

    /// A view from straight above over the whole box, for culling (everything is inside it).
    pub fn overhead(&self) -> Mat4 {
        view_along(
            Vec3::Y,
            self.lo - Vec3::splat(50.0),
            self.hi + Vec3::splat(50.0),
        )
        .0
    }

    /// The bake from what the GPU counted: per ground texel and probe the sum of the sky
    /// directions it sees (weighted) and their weight.
    /// `ground_bounce` and `probe_bounce` are the bounce as the GPU summed it: per ground
    /// texel its light (rgb), per probe four rows of its harmonics.
    pub fn finish(
        &self,
        ground_sky: &[[f32; 4]],
        probe_sky: &[[f32; 4]],
        ground_bounce: &[[f32; 4]],
        probe_bounce: &[[f32; 4]],
    ) -> LightBake {
        let _span = tracing::info_span!("light_bake_finish").entered();
        let n = self.directions.len().max(1) as f32;
        let half = crate::water::f16_bits;
        let texels = ground_sky
            .iter()
            .enumerate()
            .map(|(i, acc)| {
                let normal = Vec3::from_slice(&self.ground[2 * i + 1][..3]);
                let seen = (acc[3] / n).clamp(0.0, 1.0);
                let bent = Vec3::new(acc[0], acc[1], acc[2])
                    .try_normalize()
                    .unwrap_or(normal);
                let height = self.ground[2 * i][1];
                let light = ground_bounce.get(i).copied().unwrap_or_default();
                [
                    half(light[0].max(0.0)),
                    half(light[1].max(0.0)),
                    half(light[2].max(0.0)),
                    half(seen),
                    half(bent.x),
                    half(bent.y),
                    half(bent.z),
                    half(height),
                ]
            })
            .collect();
        // Probes in the ground take the first probe over them in their column (their own
        // index, the one whose light they show).
        let [nx, ny, nz] = self.volume.size.map(|v| v as usize);
        let mut shown: Vec<Option<usize>> = vec![None; nx * ny * nz];
        for z in 0..nz {
            for x in 0..nx {
                let ground = self.column_ground[z * nx + x];
                let mut above = None;
                for y in (0..ny).rev() {
                    let i = (y * nz + z) * nx + x;
                    let centre = self.volume.origin[1] + (y as f32 + 0.5) * self.volume.step;
                    if centre >= ground - 0.25 {
                        above = Some(i);
                    }
                    shown[i] = above;
                }
            }
        }
        let mut slabs = vec![[0u16; 4]; 4 * nx * ny * nz];
        let voxels = nx * ny * nz;
        for (i, s) in shown.iter().enumerate() {
            let (seen, bent, b) = match s {
                Some(j) => {
                    let acc = probe_sky[*j];
                    let bent = Vec3::new(acc[0], acc[1], acc[2])
                        .try_normalize()
                        .unwrap_or(Vec3::Y);
                    let b: [[f32; 4]; 4] = std::array::from_fn(|r| {
                        probe_bounce.get(4 * j + r).copied().unwrap_or_default()
                    });
                    ((acc[3] / n).clamp(0.0, 1.0), bent, b)
                }
                None => (1.0, Vec3::Y, [[0.0; 4]; 4]),
            };
            let [k0, kx, ky, kz] = b;
            slabs[i] = [half(k0[0]), half(k0[1]), half(k0[2]), half(seen)];
            // per colour its linear terms along x, y, z, then a component of the bent normal
            for (c, bent_c) in [bent.x, bent.y, bent.z].into_iter().enumerate() {
                slabs[(c + 1) * voxels + i] = [half(kx[c]), half(ky[c]), half(kz[c]), half(bent_c)];
            }
        }
        LightBake {
            ground: GroundLight {
                origin: self.ground_origin,
                texel: self.ground_texel,
                size: self.ground_size,
                texels,
            },
            volume: self.volume,
            volume_data: slabs
                .iter()
                .flatten()
                .flat_map(|h| h.to_le_bytes())
                .collect(),
        }
    }
}

/// The bake's GPU side: the depth maps a batch draws into and the pass that reads them for
/// every ground texel and probe; then the bounce's maps (the scene from straight above and
/// along the sun, the ground's albedo) and its pass.
pub(crate) struct BakeGpu {
    /// The batch's depth maps, one layer a direction, and each layer to draw into.
    pub layers: Vec<wgpu::TextureView>,
    /// The bounce's depth maps: from straight above, along the sun.
    pub zenith: wgpu::TextureView,
    pub sun: wgpu::TextureView,
    /// The ground's albedo from above (the terrain draws it, `terrain.wgsl fs_bake`), over
    /// the ground's texels; its format.
    pub albedo: wgpu::TextureView,
    group: wgpu::BindGroup,
    bounce_group: wgpu::BindGroup,
    params: wgpu::Buffer,
    ground_pipeline: wgpu::ComputePipeline,
    probe_pipeline: wgpu::ComputePipeline,
    ground_bounce_pipeline: wgpu::ComputePipeline,
    probe_bounce_pipeline: wgpu::ComputePipeline,
    ground_sky: wgpu::Buffer,
    probe_sky: wgpu::Buffer,
    ground_bounce: wgpu::Buffer,
    probe_bounce: wgpu::Buffer,
    ground_count: u32,
    probe_count: u32,
}

/// The ground albedo picture's format (`terrain.wgsl fs_bake` writes it).
pub(crate) const ALBEDO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// The albedo the bounce takes where there is no picture (a landscape): a plain ground's.
const PLAIN_ALBEDO: f32 = 0.25;
/// Every how many sky directions a bounce ray runs, and the march's step (metres) and steps.
const BOUNCE_EVERY: u32 = 8;
const BOUNCE_STEP: f32 = 1.0;
const BOUNCE_STEPS: u32 = 64;

/// Mirrors `Batch` in bake.wgsl.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BatchParams {
    counts: [u32; 4],
    map: [f32; 4],
    probe_origin: [f32; 4],
    probe_size: [u32; 4],
    offsets: [f32; 4],
}

/// Mirrors `Direction` in bake.wgsl.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DirectionRecord {
    view_proj: [[f32; 4]; 4],
    towards: [f32; 4],
}

/// Mirrors `Bounce` in bake.wgsl.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BounceParams {
    zenith: [[f32; 4]; 4],
    sun_view: [[f32; 4]; 4],
    sun: [f32; 4],
    to_sun: [f32; 4],
    zenith_y: [f32; 4],
    picture: [f32; 4],
    march: [f32; 4],
    sun_map: [f32; 4],
}

impl BakeGpu {
    /// `picture`: the ground's albedo is drawn (else a plain albedo stands for it).
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, plan: &Plan, picture: bool) -> Self {
        use wgpu::util::DeviceExt;
        let depth = |label, size: u32, layers: u32| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::targets::SHADOW_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let texture = depth("light bake maps", plan.resolution, BATCH as u32);
        let layers = (0..BATCH as u32)
            .map(|layer| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let maps = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let zenith = depth("light bake top", plan.zenith_size, 1).create_view(&Default::default());
        let sun = depth("light bake sun", plan.resolution, 1).create_view(&Default::default());
        let [gx, gz] = if picture { plan.ground_size } else { [1, 1] };
        let albedo = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("light bake albedo"),
                size: wgpu::Extent3d {
                    width: gx,
                    height: gz,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ALBEDO_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let directions: Vec<DirectionRecord> = plan
            .directions
            .iter()
            .zip(&plan.views)
            .map(|(d, v)| DirectionRecord {
                view_proj: v.to_cols_array_2d(),
                // the weight a level surface gives it over the weight the sampling gave it
                towards: [d.x, d.y, d.z, 1.0 / d.y.max(1e-3)],
            })
            .collect();
        let storage = |label, contents: &[u8], write: bool| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage: if write {
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC
                } else {
                    wgpu::BufferUsages::STORAGE
                },
            })
        };
        let directions = storage(
            "light bake directions",
            bytemuck::cast_slice(&directions),
            false,
        );
        let ground = storage(
            "light bake ground",
            bytemuck::cast_slice(&plan.ground),
            false,
        );
        let ground_count = plan.ground_texels() as u32;
        let probe_count = plan.probes() as u32;
        let zeros = |n: u32| vec![0u8; (n.max(1) as usize) * 16];
        let ground_sky = storage("light bake ground sky", &zeros(ground_count), true);
        let probe_sky = storage("light bake probe sky", &zeros(probe_count), true);
        let ground_bounce = storage("light bake ground bounce", &zeros(ground_count), true);
        let probe_bounce = storage("light bake probe bounce", &zeros(4 * probe_count), true);
        let uniform = |label, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let params = uniform("light bake batch", std::mem::size_of::<BatchParams>());
        let bounce_params = uniform("light bake bounce", std::mem::size_of::<BounceParams>());
        let (lo, ground_size) = (plan.ground_origin, plan.ground_size);
        let extent = [
            ground_size[0] as f32 * plan.ground_texel,
            ground_size[1] as f32 * plan.ground_texel,
        ];
        let bounce = BounceParams {
            zenith: plan.zenith.to_cols_array_2d(),
            sun_view: plan.sun_view.to_cols_array_2d(),
            sun: [
                plan.sun.x,
                plan.sun.y,
                plan.sun.z,
                if picture { -1.0 } else { PLAIN_ALBEDO },
            ],
            to_sun: [plan.to_sun.x, plan.to_sun.y, plan.to_sun.z, 0.0],
            zenith_y: [
                plan.zenith_y[0],
                plan.zenith_y[1],
                plan.zenith_size as f32,
                plan.zenith_size as f32,
            ],
            picture: [lo[0], lo[1], 1.0 / extent[0], 1.0 / extent[1]],
            march: [
                BOUNCE_STEP,
                BOUNCE_STEPS as f32,
                plan.hi.y,
                BOUNCE_EVERY as f32,
            ],
            sun_map: [plan.resolution as f32, plan.resolution as f32, 0.0, 0.0],
        };
        queue.write_buffer(&bounce_params, 0, bytemuck::bytes_of(&bounce));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("light bake"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/bake.wgsl").into()),
        });
        let compute = wgpu::ShaderStages::COMPUTE;
        let buffer = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: compute,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let uniform_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: compute,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture_entry = |binding, sample_type, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: compute,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light bake"),
            entries: &[
                uniform_entry(0),
                buffer(1, true),
                texture_entry(
                    2,
                    wgpu::TextureSampleType::Depth,
                    wgpu::TextureViewDimension::D2Array,
                ),
                buffer(3, true),
                buffer(4, false),
                buffer(5, false),
            ],
        });
        let bounce_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light bake bounce"),
            entries: &[
                uniform_entry(0),
                texture_entry(
                    1,
                    wgpu::TextureSampleType::Depth,
                    wgpu::TextureViewDimension::D2,
                ),
                texture_entry(
                    2,
                    wgpu::TextureSampleType::Depth,
                    wgpu::TextureViewDimension::D2,
                ),
                texture_entry(
                    3,
                    wgpu::TextureSampleType::Float { filterable: false },
                    wgpu::TextureViewDimension::D2,
                ),
                buffer(4, false),
                buffer(5, false),
            ],
        });
        fn entries<'a>(list: &[(u32, wgpu::BindingResource<'a>)]) -> Vec<wgpu::BindGroupEntry<'a>> {
            list.iter()
                .map(|(binding, resource)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: resource.clone(),
                })
                .collect()
        }
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light bake"),
            layout: &layout,
            entries: &entries(&[
                (0, params.as_entire_binding()),
                (1, directions.as_entire_binding()),
                (2, wgpu::BindingResource::TextureView(&maps)),
                (3, ground.as_entire_binding()),
                (4, ground_sky.as_entire_binding()),
                (5, probe_sky.as_entire_binding()),
            ]),
        });
        let bounce_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("light bake bounce"),
            layout: &bounce_layout,
            entries: &entries(&[
                (0, bounce_params.as_entire_binding()),
                (1, wgpu::BindingResource::TextureView(&zenith)),
                (2, wgpu::BindingResource::TextureView(&sun)),
                (3, wgpu::BindingResource::TextureView(&albedo)),
                (4, ground_bounce.as_entire_binding()),
                (5, probe_bounce.as_entire_binding()),
            ]),
        });
        let pipeline = |entry, layouts: &[Option<&wgpu::BindGroupLayout>]| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("light bake"),
                bind_group_layouts: layouts,
                immediate_size: 0,
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let sky = [Some(&layout)];
        let both = [Some(&layout), Some(&bounce_layout)];
        Self {
            layers,
            zenith,
            sun,
            albedo,
            group,
            bounce_group,
            params,
            ground_pipeline: pipeline("ground_sky", &sky),
            probe_pipeline: pipeline("probe_sky", &sky),
            ground_bounce_pipeline: pipeline("ground_bounce_main", &both),
            probe_bounce_pipeline: pipeline("probe_bounce_main", &both),
            ground_sky,
            probe_sky,
            ground_bounce,
            probe_bounce,
            ground_count,
            probe_count,
        }
    }

    /// Sets the next batch (written before its submission).
    pub fn set_batch(&self, queue: &wgpu::Queue, plan: &Plan, first: usize, count: usize) {
        let v = &plan.volume;
        let params = BatchParams {
            counts: [
                first as u32,
                count as u32,
                self.ground_count,
                self.probe_count,
            ],
            map: [
                plan.resolution as f32,
                plan.resolution as f32,
                1.0 / plan.resolution as f32,
                0.0,
            ],
            probe_origin: [v.origin[0], v.origin[1], v.origin[2], v.step],
            probe_size: [v.size[0], v.size[1], v.size[2], 0],
            offsets: [NORMAL_OFFSET, TOWARDS_OFFSET, 0.0, 0.0],
        };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
    }

    /// Counts what the batch's maps show every ground texel and probe.
    pub fn read_maps(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("light bake sky"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_pipeline(&self.ground_pipeline);
        pass.dispatch_workgroups(self.ground_count.div_ceil(64), 1, 1);
        pass.set_pipeline(&self.probe_pipeline);
        pass.dispatch_workgroups(self.probe_count.div_ceil(64), 1, 1);
    }

    /// The bounce, once its maps are drawn.
    pub fn bounce(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("light bake bounce"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_bind_group(1, &self.bounce_group, &[]);
        pass.set_pipeline(&self.ground_bounce_pipeline);
        pass.dispatch_workgroups(self.ground_count.div_ceil(64), 1, 1);
        pass.set_pipeline(&self.probe_bounce_pipeline);
        pass.dispatch_workgroups(self.probe_count.div_ceil(64), 1, 1);
    }

    /// What the ground texels and probes counted, read back (waits for the GPU): their sky,
    /// then their bounce.
    pub fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<[Vec<[f32; 4]>; 4]> {
        let read = |buffer: &wgpu::Buffer, count: u32| -> Result<Vec<[f32; 4]>> {
            let size = u64::from(count.max(1)) * 16;
            let staging = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("light bake read"),
                size,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, size);
            queue.submit([encoder.finish()]);
            let slice = staging.slice(..);
            let (send, done) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = send.send(r);
            });
            device.poll(wgpu::PollType::wait_indefinitely())?;
            done.recv()??;
            let data = staging.get_mapped_range(..)?;
            let mut out: Vec<[f32; 4]> = bytemuck::cast_slice(&data).to_vec();
            out.truncate(count as usize);
            Ok(out)
        };
        Ok([
            read(&self.ground_sky, self.ground_count)?,
            read(&self.probe_sky, self.probe_count)?,
            read(&self.ground_bounce, self.ground_count)?,
            read(&self.probe_bounce, 4 * self.probe_count)?,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_directions_weigh_a_level_surface_evenly() {
        let dirs = sky_directions(SKY_DIRECTIONS);
        assert!(
            dirs.iter()
                .all(|d| (d.length() - 1.0).abs() < 1e-5 && d.y > 0.0)
        );
        // cosine-weighted: their mean is the bent normal of an open level surface, straight up
        // and two thirds high
        let mean = dirs.iter().copied().sum::<Vec3>() / dirs.len() as f32;
        assert!(mean.x.abs() < 0.02 && mean.z.abs() < 0.02, "{mean}");
        assert!((mean.y - 2.0 / 3.0).abs() < 0.01, "{mean}");
    }

    #[test]
    fn a_bake_reads_back_what_it_wrote() {
        let source = GroundSource::Terrain {
            origin: -2.0,
            span: 4,
            heights: (0..25).map(|i| i as f32 * 0.1).collect(),
        };
        let plan = Plan::new(&source, Vec3::Y, Vec3::ONE);
        let ground = vec![[0.0, 1.0, 0.0, 64.0]; plan.ground_texels()];
        let probes = vec![[0.0, 2.0, 0.0, 128.0]; plan.probes()];
        let bake = plan.finish(&ground, &probes, &[], &[]);
        assert_eq!(bake.ground.size, [8, 8]);
        assert!(bake.ground_sky().iter().all(|&s| (s - 0.5).abs() < 1e-3));
        let back = LightBake::from_bytes(&bake.to_bytes()).unwrap();
        assert_eq!(back, bake);
        assert!(LightBake::from_bytes(&bake.to_bytes()[..40]).is_err());
    }
}
