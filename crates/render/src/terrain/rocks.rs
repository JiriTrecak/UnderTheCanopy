//! Cliff kits (the Charred biome's walls): modelled rock pieces the generator stands along
//! every wall run (`canopy_scene::kit`), drawn as the terrain's own rock. Render only.
//!
//! - **Layout**: what the generator decided, as data: the paths the pieces bend along (the
//!   cells' edge at the wall's top, mitred where it turns), and each piece's model, place
//!   on its path (or its rigid corner) and stacking.
//! - **Baking**: each piece's model, from the pack, deformed onto its place as a spline
//!   mesh (model x along the path's arc length, z along its mitred normal, y down from the
//!   wall's top scaled to the drop), merged into one mesh per kit.
//! - **Drawing**: in the terrain's shader (`fs_rock`), so rock near the wall's top takes
//!   the ground's composite (`ground_at`, as the wall tops do); culled in runs for the
//!   camera and the sun's map like the walls ([`crate::dressing`]).
//! - **Material**: a piece with baked textures (albedo, normal, occlusion and roughness,
//!   as scenery rock carries them) is shaded from them exactly as scenery is, so kit and
//!   masses read as one stone. The textures are layers of the terrain's tile arrays (the
//!   shader stage has no texture bindings to spare), so they must have the tiles' size.
//!   A piece without them is its vertex colour with the kit's rock texture as grain.

use crate::dressing::{BRIDGE_INDICES, CliffRun, box_visible, runs_by};
use crate::environment::RockLook;
use crate::{shadow::CasterCull, targets};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Vec2, Vec3, Vec4};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use wgpu::util::DeviceExt;

/// How far behind the cells' edge rock reads the plateau's ground (as a wall's top does):
/// past the cell the wall crosses, whose low side is the ground at the wall's foot.
const GROUND_SAMPLE: f32 = 1.1;

/// A line pieces bend along: the cells' edge at a wall run's top.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RockPath {
    /// World x, z along the edge, in the run's direction (the drop on its right… +Z side).
    pub points: Vec<Vec2>,
    /// Per point: out over the drop, mitred: one metre out from the edge along each
    /// segment's normal (`outward · normal = 1` for both segments a point joins).
    pub outward: Vec<Vec2>,
    /// Per point: the wall's top (the plateau's height) and its drop to the foot, metres.
    pub top: Vec<f32>,
    pub drop: Vec<f32>,
}

/// Where along its path, or at which corner, a piece stands.
#[derive(Debug, Clone, PartialEq)]
pub enum RockPlace {
    /// Bent along path `path` from arc length `from` (model x = 0) to `to` (x = the
    /// piece's length).
    Bent { path: usize, from: f32, to: f32 },
    /// Unbent, its origin at `origin` (x, z) with model +X along `along` (a unit vector),
    /// its arms turning by `turn` radians (−π/2 an outer corner, π/2 an inner one); top
    /// and drop as a path's.
    Rigid {
        origin: Vec2,
        along: Vec2,
        turn: f32,
        top: f32,
        drop: f32,
    },
}

/// One placed piece.
#[derive(Debug, Clone, PartialEq)]
pub struct RockPiece {
    /// Pack model name.
    pub model: String,
    /// Its nominal length (model x of a straight piece's far end).
    pub length: f32,
    pub place: RockPlace,
    /// Where the piece's y = 0 stands below the wall's top in its stack (0 for the top
    /// piece, −6 for one under a two-level piece), in nominal metres.
    pub offset: f32,
    /// Its own nominal height (3 m a level it stands for): its features move within it.
    pub height: f32,
    /// The stack's nominal drop (3 m a level): the wall's real drop over it scales y.
    pub nominal: f32,
    /// Metres its top runs back from the edge as rock the ground stops at (a plate); 0
    /// for a piece whose top is the plateau's ground.
    pub plate: f32,
    /// How this piece differs from its model, so no run reads as repeated modules.
    pub vary: Vary,
}

/// One piece's variation from its model (seeded by where it stands).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vary {
    /// Mirrored along the wall (x → length − x).
    pub mirror: bool,
    /// Scale of the face's bulge out over the drop (z > 0).
    pub depth: f32,
    /// Metres the lip and face stand back from the edge (≤ 0: never out over the drop).
    pub shift: f32,
    /// Exponent on the share of the way down the face: below 1 the face's features rise,
    /// above 1 they sink; the top and the foot stay.
    pub height: f32,
    /// Metres the face below the lip stands out (or back) as a whole, so overlapping
    /// neighbours show varied bulges; the lip keeps to the edge.
    pub bulge: f32,
    /// Radians a straight piece turns about its middle.
    pub yaw: f32,
    /// Metres the whole piece stands higher (or lower): its top plate proud of the plateau
    /// or sunk into it.
    pub lift: f32,
}

impl Default for Vary {
    fn default() -> Self {
        Self {
            mirror: false,
            depth: 1.0,
            shift: 0.0,
            height: 1.0,
            bulge: 0.0,
            yaw: 0.0,
            lift: 0.0,
        }
    }
}

/// A plain face of rock down a wall where no pieces stand: between those along a tall
/// wall's top and those at its foot, or on under the foot (into the ground the wall stands
/// on, or down through water). Along path `path` from arc length `from` to `to`, from
/// `upper` down to `lower` nominal metres below the wall's top (of `nominal`, the whole
/// drop's: the wall's real drop scales them as it does the pieces'; past `nominal` they
/// run on under the foot metre for metre).
#[derive(Debug, Clone, PartialEq)]
pub struct RockSheet {
    pub path: usize,
    pub from: f32,
    pub to: f32,
    pub upper: f32,
    pub lower: f32,
    pub nominal: f32,
}

/// One kit's pieces on a map, in its rock material.
#[derive(Debug, Clone, PartialEq)]
pub struct RockKit {
    pub rock: RockLook,
    pub paths: Vec<RockPath>,
    pub pieces: Vec<RockPiece>,
    pub sheets: Vec<RockSheet>,
}

/// Every kit's pieces on a map ([`super::TerrainDesc::rocks`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RockLayout {
    pub kits: Vec<RockKit>,
}

/// A piece's geometry in model space.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PieceModel {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// The piece's own look per vertex (`COLOR_0`, linear): its albedo × baked occlusion,
    /// which modulates the strata; white without.
    pub colors: Vec<Vec3>,
    /// `TEXCOORD_0` per vertex (none: no textures).
    pub uvs: Vec<Vec2>,
    pub indices: Vec<u32>,
    /// Its baked textures, when its material has a base colour image.
    pub textures: Option<PieceTextures>,
}

/// A piece's baked material: pack texture entries, and where they landed in the terrain's
/// tile arrays.
#[derive(Debug, Clone, PartialEq)]
pub struct PieceTextures {
    /// Base colour (sRGB).
    pub albedo: String,
    /// Tangent-space normal map (glTF's: green up the image).
    pub normal: Option<String>,
    /// The occlusion and roughness image (glTF's layout: r occlusion, g roughness).
    pub surface: Option<String>,
    /// Which of `surface`'s channels the material reads.
    pub occlusion: bool,
    pub rough: bool,
    /// The material's linear base colour and roughness factors.
    pub color: Vec3,
    pub roughness: f32,
    /// Layers in the terrain's albedo, normal and occlusion arrays (the terrain assigns
    /// them when it builds the arrays).
    pub layers: [u32; 3],
}

/// The most layers a tile array holds (WebGPU's limit, and a vertex's 8 bits each).
pub const MAX_TILE_LAYERS: usize = 256;

const TEXTURED: u32 = 1 << 24;
const HAS_NORMAL: u32 = 1 << 25;
const HAS_OCCLUSION: u32 = 1 << 26;
const HAS_ROUGHNESS: u32 = 1 << 27;
const PLATE: u32 = 1 << 28;
/// A vertex of a plain face ([`RockSheet`]): the kit's rock alone, whatever the pieces are.
const SHEET: u32 = 1 << 29;

impl PieceTextures {
    /// What a vertex carries: the layers and which maps there are.
    fn bits(&self) -> u32 {
        let [albedo, normal, surface] = self.layers;
        let mut bits = TEXTURED | albedo;
        if self.normal.is_some() {
            bits |= HAS_NORMAL | normal << 8;
        }
        if self.surface.is_some() {
            bits |= surface << 16;
            if self.occlusion {
                bits |= HAS_OCCLUSION;
            }
            if self.rough {
                bits |= HAS_ROUGHNESS;
            }
        }
        bits
    }
}

impl PieceModel {
    /// The full mesh of pack model `name` (every section, level 0).
    pub fn from_pack(pack: &canopy_assets::Pack, name: &str) -> Result<Self> {
        let model = pack.model(name).with_context(|| name.to_owned())?;
        let meta = &model.meta;
        let (min, extent) = (
            Vec3::from(meta.position_min),
            Vec3::from(meta.position_extent),
        );
        let vertices = model.vertices();
        let positions = vertices
            .iter()
            .map(|v| {
                let q = Vec3::new(
                    f32::from(v.position[0]),
                    f32::from(v.position[1]),
                    f32::from(v.position[2]),
                ) / 65535.0;
                min + q * extent
            })
            .collect();
        let normals = vertices.iter().map(|v| octahedral(v.normal)).collect();
        let uvs = vertices
            .iter()
            .map(|v| Vec2::from(model.uv(v.uv)))
            .collect();
        // One material a piece: its first section's.
        let textures = meta
            .sections
            .first()
            .and_then(|s| meta.materials.get(s.material as usize))
            .and_then(|m| {
                let t = &m.textures;
                let albedo = t.base_color.clone()?;
                let surface = t.metallic_roughness.clone().or(t.occlusion.clone());
                Some(PieceTextures {
                    albedo,
                    normal: t.normal.clone(),
                    occlusion: surface.is_some() && t.occlusion == surface,
                    rough: surface.is_some() && t.metallic_roughness == surface,
                    surface,
                    color: Vec3::new(m.base_color[0], m.base_color[1], m.base_color[2]),
                    roughness: m.roughness,
                    layers: [0; 3],
                })
            });
        let colors = match model.colors() {
            Some(colors) => colors
                .iter()
                .map(|c| Vec3::new(linear(c[0]), linear(c[1]), linear(c[2])))
                .collect(),
            None => vec![Vec3::ONE; vertices.len()],
        };
        let source = model.indices();
        let mut indices = Vec::with_capacity(source.len());
        for section in &meta.sections {
            for i in section.first_index..section.first_index + section.index_count {
                indices.push(source.get(i as usize) + section.base_vertex);
            }
        }
        Ok(Self {
            positions,
            normals,
            colors,
            uvs,
            indices,
            textures,
        })
    }
}

/// Every model `layout`'s pieces name, from the pack (one that cannot be read is left out
/// with a warning, and its pieces are not shown).
pub fn models(pack: &canopy_assets::Pack, layout: &RockLayout) -> BTreeMap<String, PieceModel> {
    let mut out = BTreeMap::new();
    let mut missing = std::collections::BTreeSet::new();
    for piece in layout.kits.iter().flat_map(|k| &k.pieces) {
        if out.contains_key(&piece.model) || missing.contains(&piece.model) {
            continue;
        }
        match PieceModel::from_pack(pack, &entry(&piece.model)) {
            Ok(m) => {
                out.insert(piece.model.clone(), m);
            }
            Err(e) => {
                tracing::warn!(model = piece.model, error = %e, "cliff kit piece not shown");
                missing.insert(piece.model.clone());
            }
        }
    }
    out
}

/// A display value (sRGB, 0–255) in linear light.
fn linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A kit's model reference as a pack entry: an asset id names its first geometry.
fn entry(model: &str) -> String {
    if model.contains('/') {
        model.to_owned()
    } else {
        format!("{model}/geometry.glb")
    }
}

/// Decodes an octahedral snorm16 normal.
fn octahedral(e: [i16; 2]) -> Vec3 {
    let (x, y) = (f32::from(e[0]) / 32767.0, f32::from(e[1]) / 32767.0);
    let z = 1.0 - x.abs() - y.abs();
    let t = (-z).max(0.0);
    let sign = |v: f32| if v >= 0.0 { 1.0 } else { -1.0 };
    Vec3::new(x - t * sign(x), y - t * sign(y), z).normalize_or(Vec3::Y)
}

/// One vertex of a kit's baked rock.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct RockVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// Where its ground is read (world x, z): over the plateau behind the wall's edge.
    pub at: [f32; 2],
    /// Metres below the wall's top.
    pub below: f32,
    /// How open the surface is (its hollows darker), 1 open.
    pub occlusion: f32,
    /// The piece's own albedo × baked occlusion (linear; white where a kit's pieces carry
    /// none, which then shade with the rock texture alone).
    pub tint: [f32; 3],
    /// Its place in the piece's textures.
    pub uv: [f32; 2],
    /// The surface's roughness (a textured piece's factor on its map).
    pub rough: f32,
    /// On a plate: how much of the plateau's ground dusts the rock here, 1 at the
    /// plate's back fading out forwards.
    pub dust: f32,
    /// The piece's texture layers (8 bits each: albedo, normal, surface) and what it
    /// carries ([`PieceTextures::bits`], [`PLATE`]).
    pub layers: u32,
}

/// Metres from a plate's back over which the plateau's ground dusts it.
pub const PLATE_DUST: f32 = 0.5;

/// A kit's baked rock: triangles over `vertices`, piece after piece along each run.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RockMesh {
    pub vertices: Vec<RockVertex>,
    pub indices: Vec<u32>,
}

/// A path's frame at an arc length: the point on the edge, the mitred outward vector, and
/// the wall's top and drop there.
struct Frame {
    point: Vec2,
    outward: Vec2,
    top: f32,
    drop: f32,
}

/// A path ready for evaluation: its arc lengths.
struct Walk<'a> {
    path: &'a RockPath,
    arc: Vec<f32>,
}

impl<'a> Walk<'a> {
    fn new(path: &'a RockPath) -> Self {
        let mut arc = Vec::with_capacity(path.points.len());
        let mut s = 0.0;
        for (i, p) in path.points.iter().enumerate() {
            if i > 0 {
                s += (*p - path.points[i - 1]).length();
            }
            arc.push(s);
        }
        Self { path, arc }
    }

    /// The frame at arc length `s`, extended straight past either end.
    fn at(&self, s: f32) -> Frame {
        let p = self.path;
        let n = p.points.len();
        if n < 2 {
            return Frame {
                point: p.points.first().copied().unwrap_or_default(),
                outward: Vec2::Y,
                top: p.top.first().copied().unwrap_or_default(),
                drop: p.drop.first().copied().unwrap_or_default(),
            };
        }
        // The segment holding s: the first whose end lies past it (the last for beyond).
        let i = self.arc[1..n - 1].partition_point(|&a| a <= s);
        let (a, b) = (i, i + 1);
        let length = (self.arc[b] - self.arc[a]).max(1e-4);
        let u = (s - self.arc[a]) / length;
        let clamped = u.clamp(0.0, 1.0);
        Frame {
            point: p.points[a] + (p.points[b] - p.points[a]) * u,
            outward: p.outward[a] + (p.outward[b] - p.outward[a]) * clamped,
            top: p.top[a] + (p.top[b] - p.top[a]) * clamped,
            drop: p.drop[a] + (p.drop[b] - p.drop[a]) * clamped,
        }
    }
}

/// Where a model-space point (x, z) on a corner reads its ground: pushed behind both arms'
/// edges by [`GROUND_SAMPLE`] where its corner is convex (the plateau is the meeting of
/// both sides), behind the nearer one where it is concave.
fn corner_ground(p: Vec2, turn: f32) -> Vec2 {
    let first = Vec2::Y;
    let second = Vec2::new(-turn.sin(), turn.cos());
    let depth = |p: Vec2, n: Vec2| p.dot(n) + GROUND_SAMPLE;
    if turn < 0.0 {
        let mut p = p;
        for n in [first, second] {
            let d = depth(p, n);
            if d > 0.0 {
                p -= n * d;
            }
        }
        p
    } else {
        let (d1, d2) = (depth(p, first), depth(p, second));
        if d1 <= 0.0 || d2 <= 0.0 {
            p
        } else if d1 <= d2 {
            p - first * d1
        } else {
            p - second * d2
        }
    }
}

/// Whether a kit's pieces carry their own colour (`COLOR_0`): then the rock is shaded
/// from it, the rock texture adding only grain.
fn coloured(mesh: &RockMesh) -> bool {
    mesh.vertices
        .iter()
        .any(|v| v.layers & TEXTURED == 0 && v.tint.iter().any(|&c| c < 0.99))
}

/// Smooth value noise in 0…1 over world metres (deterministic: integer hashes only).
fn noise(p: Vec2) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let h = |x: f32, z: f32| {
        let mut v = (x as i32 as u32)
            .wrapping_mul(0x8da6_b343)
            .wrapping_add((z as i32 as u32).wrapping_mul(0xd816_3841));
        v ^= v >> 13;
        v = v.wrapping_mul(0x5bd1_e995);
        v ^= v >> 15;
        (v & 0xffff) as f32 / 65535.0
    };
    let u = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let (a, b) = (h(cell.x, cell.y), h(cell.x + 1.0, cell.y));
    let (c, d) = (h(cell.x, cell.y + 1.0), h(cell.x + 1.0, cell.y + 1.0));
    let top = a + (b - a) * u.x;
    let bottom = c + (d - c) * u.x;
    top + (bottom - top) * u.y
}

/// How the lip breaks at world (x, z): how far it sinks and how far it bites back from
/// the edge, metres up to `sink` and `bite`. Noise in two octaves each, so the top line
/// wanders down and in along a run without a rhythm, and joins across pieces.
fn lip_break(xz: Vec2, sink: f32, bite: f32) -> (f32, f32) {
    let down = noise(xz / 2.7) * 0.6 + noise(xz / 0.8 + Vec2::splat(17.3)) * 0.4;
    let back =
        noise(xz / 3.3 + Vec2::splat(41.7)) * 0.55 + noise(xz / 1.1 + Vec2::splat(5.9)) * 0.45;
    (
        sink * smooth(0.3, 0.8, down),
        bite * smooth(0.28, 0.82, back),
    )
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How the lip breaks over a kit: [`lip_break`]'s amounts.
#[derive(Clone, Copy)]
struct Lip {
    sink: f32,
    bite: f32,
}

/// A model point's place in the world, its ground point and the wall's top there: the
/// piece's variation in model space (fading out towards a straight piece's ends, so
/// neighbours meet exactly), the lip's break by world noise, then its place.
fn place(piece: &RockPiece, walks: &[Walk], lip: Lip, p: Vec3) -> (Vec3, Vec2, f32) {
    let v = &piece.vary;
    let nominal = piece.nominal.max(0.5);
    let x = if v.mirror { piece.length - p.x } else { p.x };
    let ends = match piece.place {
        RockPlace::Bent { .. } => smooth(0.0, 0.9, x.min(piece.length - x)),
        RockPlace::Rigid { .. } => 0.0,
    };
    // A straight piece turns a little about its middle (as one laid by hand), and steps
    // back by as much as the turn swings an end out, so its lip stays behind the edge.
    let (x, z) = match piece.place {
        RockPlace::Bent { .. } if v.yaw != 0.0 => {
            let (sin, cos) = v.yaw.sin_cos();
            let half = piece.length * 0.5;
            let dx = x - half;
            (
                half + dx * cos - p.z * sin,
                dx * sin + p.z * cos - (half * sin).abs(),
            )
        }
        _ => (x, p.z),
    };
    let mut z = z;
    if z > 0.0 {
        z *= 1.0 + (v.depth - 1.0) * ends;
    }
    z += v.shift * ends * smooth(-1.0, -0.3, z);
    // The whole face below the lip out or back, never the lip itself.
    if matches!(piece.place, RockPlace::Bent { .. }) {
        z += v.bulge * smooth(0.8, 1.8, -(piece.offset + p.y)) * smooth(-0.6, 0.0, p.z);
    }
    // Height: the face's features move up or down within the piece's own height, its top
    // and its foot stay (so the pieces of a stack keep meeting, however tall the wall).
    let height = 1.0 + (v.height - 1.0) * ends;
    let own = piece.height.max(0.5);
    let t = -(p.y + v.lift) / own;
    let warped = if t <= 0.0 {
        t
    } else if t <= 1.0 {
        t.powf(height)
    } else {
        1.0 + (t - 1.0) * height
    };
    let yy = piece.offset - warped * own;
    // The lip breaks: near the top it bites back from the edge (along the nearer edge's
    // normal on a corner) and sinks, by world noise at the nearest point of the edge.
    let near_top = 1.0 - smooth(0.0, 1.8, -yy);
    let bitten = |depth: f32, bite: f32| bite * smooth(-1.7, 0.0, depth) * near_top;
    let (xz, ground, top, drop, z, sink) = match &piece.place {
        RockPlace::Bent { path, from, to } => {
            let scale = (to - from) / piece.length.max(0.1);
            let f = walks[*path].at(from + x * scale);
            let (sink, bite) = lip_break(f.point, lip.sink, lip.bite);
            let z = z - bitten(z, bite);
            (
                f.point + f.outward * z,
                f.point + f.outward * z.min(-GROUND_SAMPLE),
                f.top,
                f.drop,
                z,
                sink,
            )
        }
        RockPlace::Rigid {
            origin,
            along,
            turn,
            top,
            drop,
        } => {
            let out = Vec2::new(-along.y, along.x);
            let at = |l: Vec2| *origin + *along * l.x + out * l.y;
            let local = Vec2::new(x, z);
            // The nearer of the corner's two edges (the incoming one along −X, the
            // outgoing one turned by `turn`): its point and normal, so the lip meets the
            // straight pieces' at the arms' ends.
            let second = Vec2::new(turn.cos(), turn.sin());
            let on_first = Vec2::new(x.min(0.0), 0.0);
            let on_second = second * local.dot(second).max(0.0);
            let (edge, normal) =
                if (local - on_first).length_squared() <= (local - on_second).length_squared() {
                    (on_first, Vec2::Y)
                } else {
                    (on_second, Vec2::new(-second.y, second.x))
                };
            let (sink, bite) = lip_break(at(edge), lip.sink, lip.bite);
            let depth = (local - edge).dot(normal);
            let local = local - normal * bitten(depth, bite);
            let g = corner_ground(local, *turn);
            (at(local), at(g), *top, *drop, depth, sink)
        }
    };
    // Never squashed much: where the drop gives out (a ramp's side) the foot sinks.
    let k = (drop / nominal).max(0.75);
    let mut y = if yy < 0.0 { top + yy * k } else { top + yy };
    y -= sink * smooth(-0.5, 0.05, z) * near_top;
    (Vec3::new(xz.x, y, xz.y), ground, top)
}

/// Bakes `kit`'s pieces: each model from `models` (none: the piece is left out and the
/// caller warned) deformed onto its place, one mesh in piece order. Normals follow the
/// deformation (its Jacobian by central differences).
pub fn bake(kit: &RockKit, models: &mut impl FnMut(&str) -> Option<Arc<PieceModel>>) -> RockMesh {
    let _span = tracing::info_span!("rocks_bake", pieces = kit.pieces.len()).entered();
    let walks: Vec<Walk> = kit.paths.iter().map(Walk::new).collect();
    let lip = Lip {
        sink: kit.rock.lip_sink,
        bite: kit.rock.lip_bite,
    };
    let mut out = RockMesh::default();
    const E: f32 = 0.02;
    // The pieces' faces' own colour (COLOR_0 where it faces sideways), for the sheets.
    let (mut face_colour, mut faces) = (Vec3::ZERO, 0.0f32);
    for piece in &kit.pieces {
        let Some(model) = models(&piece.model) else {
            continue;
        };
        let base = out.vertices.len() as u32;
        // A plate is the artist's rock as modelled: its edge is not broken further.
        let lip = if piece.plate > 0.0 {
            Lip {
                sink: 0.0,
                bite: 0.0,
            }
        } else {
            lip
        };
        let textures = model.textures.as_ref();
        let layers =
            textures.map_or(0, PieceTextures::bits) | if piece.plate > 0.0 { PLATE } else { 0 };
        for (i, ((&p, &n), &color)) in model
            .positions
            .iter()
            .zip(&model.normals)
            .zip(&model.colors)
            .enumerate()
        {
            if n.y.abs() < 0.5 {
                face_colour += color;
                faces += 1.0;
            }
            let (world, ground, top) = place(piece, &walks, lip, p);
            let d = |axis: Vec3| {
                (place(piece, &walks, lip, p + axis * E).0
                    - place(piece, &walks, lip, p - axis * E).0)
                    / (2.0 * E)
            };
            let jacobian = Mat3::from_cols(d(Vec3::X), d(Vec3::Y), d(Vec3::Z));
            let normal = if jacobian.determinant().abs() > 1e-6 {
                (jacobian.inverse().transpose() * n).normalize_or(n)
            } else {
                n
            };
            out.vertices.push(RockVertex {
                position: world.to_array(),
                normal: normal.to_array(),
                at: ground.to_array(),
                below: top - world.y,
                occlusion: 1.0,
                tint: textures.map_or(color, |t| t.color).to_array(),
                uv: model.uvs.get(i).copied().unwrap_or_default().to_array(),
                rough: textures.map_or(kit.rock.roughness, |t| t.roughness),
                dust: if piece.plate > 0.0 {
                    1.0 - smooth(0.0, PLATE_DUST, p.z + piece.plate)
                } else {
                    0.0
                },
                layers,
            });
        }
        // Slivers (an area under 1 % of the longest edge squared) are left out: on open
        // generated shells they show as dark flaps.
        let sliver = |t: &[u32]| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| model.positions[i as usize]);
            let longest = (b - a)
                .length_squared()
                .max((c - b).length_squared())
                .max((a - c).length_squared());
            (b - a).cross(c - a).length() * 0.5 < 0.01 * longest
        };
        for t in model.indices.chunks_exact(3).filter(|t| !sliver(t)) {
            if piece.vary.mirror {
                out.indices.extend([base + t[0], base + t[2], base + t[1]]);
            } else {
                out.indices.extend([base + t[0], base + t[1], base + t[2]]);
            }
        }
    }
    let tint = if faces > 0.0 {
        face_colour / faces
    } else {
        Vec3::ONE
    };
    for sheet in &kit.sheets {
        if let Some(walk) = walks.get(sheet.path) {
            face(sheet, walk, kit.rock.roughness, tint, &mut out);
        }
    }
    weld(&mut out);

    out
}

/// The widest and tallest a sheet's facets get, metres.
const SHEET_STEP: f32 = 2.0;
/// How far above its top and below its foot a sheet's hidden rows lie, and how far behind
/// the edge line they and its hidden ends do, metres.
const SHEET_TUCK: (f32, f32) = (0.5, 0.6);
/// The most a sheet stands out from the edge line, metres: at its top it starts on the
/// line, under the pieces above, and swells from there in ribs running down the face.
const SHEET_RELIEF: f32 = 0.9;

/// Bakes `sheet` onto `walk`: a face in broad facets out from the edge line in tall ribs
/// (by noise along the path, so it is no plane and has no level lines), its top, foot and
/// ends turned back into the wall behind the pieces round it. Untextured: it shades with
/// the kit's rock in `tint`, the pieces' faces' colour (white: the rock texture as it is).
/// Under a wall's foot it stands no further out than the foot's own face and leans back
/// into the wall as it goes down, so wherever the ground or a bed lies lower than the foot
/// it shows as rock set back under the pieces.
fn face(sheet: &RockSheet, walk: &Walk, roughness: f32, tint: Vec3, out: &mut RockMesh) {
    let (upper, lower) = (sheet.upper, sheet.lower);
    if sheet.to - sheet.from < 0.1 || lower - upper < 0.1 {
        return;
    }
    // Columns: the path's own vertices (its mitres) and steps between; one more behind
    // each end.
    let mut stops = vec![sheet.from];
    stops.extend(
        walk.arc
            .iter()
            .copied()
            .filter(|&a| a > sheet.from + 0.05 && a < sheet.to - 0.05),
    );
    stops.push(sheet.to);
    let mut columns: Vec<(f32, bool)> = vec![(sheet.from, true)];
    for pair in stops.windows(2) {
        let steps = ((pair[1] - pair[0]) / SHEET_STEP).ceil().max(1.0) as usize;
        let first = usize::from(columns.len() > 1);
        columns.extend((first..=steps).map(|i| {
            (
                pair[0] + (pair[1] - pair[0]) * i as f32 / steps as f32,
                false,
            )
        }));
    }
    columns.push((sheet.to, true));
    // Rows, in nominal metres below the top: one behind the pieces above, the face, one
    // behind the pieces below.
    let steps = ((lower - upper) / SHEET_STEP).ceil().max(1.0) as usize;
    let mut rows: Vec<(f32, bool)> = vec![(upper - SHEET_TUCK.0, true)];
    rows.extend((0..=steps).map(|i| (upper + (lower - upper) * i as f32 / steps as f32, false)));
    rows.push((lower + SHEET_TUCK.0, true));

    let nominal = sheet.nominal.max(0.5);
    let base = out.vertices.len();
    for &(s, end) in &columns {
        let f = walk.at(s);
        let k = (f.drop / nominal).max(0.75);
        for &(yy, hidden) in &rows {
            let y = f.top - yy.min(nominal) * k - (yy - nominal).max(0.0);
            // Ribs: broad along the wall, long down it, each path's its own.
            let along = s + sheet.path as f32 * 37.7;
            let grain = noise(Vec2::new(along / 3.5, y / 11.0)) * 0.65
                + noise(Vec2::new(along / 1.4 + 23.1, y / 4.0)) * 0.35;
            let z = if end || hidden {
                -SHEET_TUCK.1
            } else if upper >= nominal {
                0.08 + 0.1 * grain - 0.1 * (yy - upper) / (lower - upper)
            } else {
                0.05 + SHEET_RELIEF * grain * smooth(0.0, 1.5, yy - upper)
            };
            let xz = f.point + f.outward * z;
            out.vertices.push(RockVertex {
                position: [xz.x, y, xz.y],
                normal: [0.0; 3],
                at: (f.point - f.outward * GROUND_SAMPLE).to_array(),
                below: f.top - y,
                occlusion: 1.0,
                tint: tint.to_array(),
                uv: [0.0; 2],
                rough: roughness,
                dust: 0.0,
                layers: SHEET,
            });
        }
    }
    // Two triangles a facet, all wound as the face's first, which looks out over the drop
    // (so the turned-back ends and rows look away from the sheet); normals from the facets.
    let height = rows.len();
    let at = |c: usize, r: usize| base + c * height + r;
    let corner = |i: usize| Vec3::from(out.vertices[i].position);
    let flip = {
        let o = walk.at((columns[1].0 + columns[2].0) * 0.5).outward;
        let across = corner(at(2, 1)) - corner(at(1, 1));
        let down = corner(at(1, 2)) - corner(at(1, 1));
        across.cross(down).dot(Vec3::new(o.x, 0.0, o.y)) < 0.0
    };
    let mut normals = vec![Vec3::ZERO; columns.len() * height];
    let mut indices = Vec::with_capacity((columns.len() - 1) * (height - 1) * 6);
    for c in 0..columns.len() - 1 {
        for r in 0..height - 1 {
            let quad = [at(c, r), at(c + 1, r), at(c + 1, r + 1), at(c, r + 1)];
            for t in [[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]] {
                let t = if flip { [t[0], t[2], t[1]] } else { t };
                let [a, b, c] = t.map(corner);
                let normal = (b - a).cross(c - a);
                for i in t {
                    normals[i - base] += normal;
                }
                indices.extend(t.map(|i| i as u32));
            }
        }
    }
    out.indices.extend(indices);
    for (v, n) in out.vertices[base..].iter_mut().zip(&normals) {
        v.normal = n.normalize_or(Vec3::Y).to_array();
    }
}

/// Shading for bulk, not facets: vertices at one point (a piece's UV seams, neighbouring
/// pieces' ends) become one, normals are smoothed over their neighbours (low-poly rock
/// reads as rounded masses, and no seam shows), and hollows darken by how far they sink
/// below their neighbours (crevices dark, bulges open). Textured pieces keep their own
/// normals (their hard breaks are authored) and take their hollows from their maps.
fn weld(mesh: &mut RockMesh) {
    let _span = tracing::info_span!("rocks_weld", vertices = mesh.vertices.len()).entered();
    let key = |p: [f32; 3]| p.map(|c| (c * 200.0).round() as i64);
    // One point per position.
    let mut points: BTreeMap<[i64; 3], u32> = BTreeMap::new();
    let point: Vec<u32> = mesh
        .vertices
        .iter()
        .map(|v| {
            let next = points.len() as u32;
            *points.entry(key(v.position)).or_insert(next)
        })
        .collect();
    let n = points.len();
    let mut position = vec![Vec3::ZERO; n];
    let mut normal = vec![Vec3::ZERO; n];
    for (v, &p) in mesh.vertices.iter().zip(&point) {
        position[p as usize] = Vec3::from(v.position);
        normal[p as usize] += Vec3::from(v.normal);
    }
    // Neighbours along the triangles' edges (sorted, so the result never depends on order).
    let mut edges: Vec<(u32, u32)> = Vec::with_capacity(mesh.indices.len() * 2);
    for t in mesh.indices.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| point[i as usize]);
        for (x, y) in [(a, b), (b, c), (c, a)] {
            if x != y {
                edges.push((x, y));
                edges.push((y, x));
            }
        }
    }
    edges.sort_unstable();
    edges.dedup();
    let mut normal: Vec<Vec3> = normal.iter().map(|v| v.normalize_or(Vec3::Y)).collect();
    for _ in 0..2 {
        let mut next = normal.clone();
        for &(a, b) in &edges {
            next[a as usize] += normal[b as usize] * 0.5;
        }
        normal = next.iter().map(|v| v.normalize_or(Vec3::Y)).collect();
    }
    // Cavity: how far the neighbours' centre stands out along the normal, per edge length.
    let mut centre = vec![(Vec3::ZERO, 0u32, 0.0f32); n];
    for &(a, b) in &edges {
        let c = &mut centre[a as usize];
        c.0 += position[b as usize];
        c.1 += 1;
        c.2 += (position[b as usize] - position[a as usize]).length();
    }
    let cavity: Vec<f32> = (0..n)
        .map(|i| {
            let (sum, count, length) = centre[i];
            if count == 0 {
                return 1.0;
            }
            let mean = sum / count as f32;
            let depth = (mean - position[i]).dot(normal[i]) / (length / count as f32).max(1e-3);
            (1.0 - depth.max(0.0) * 1.6).clamp(0.35, 1.0)
        })
        .collect();
    for (v, &p) in mesh.vertices.iter_mut().zip(&point) {
        if v.layers & TEXTURED != 0 {
            continue;
        }
        v.normal = normal[p as usize].to_array();
        v.occlusion *= cavity[p as usize];
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct RockUniform {
    /// 1 / tile, 1 / band, roughness, paint depth.
    params: [f32; 4],
    /// The rock texture's albedo and normal layers in the terrain's tile arrays (none: no
    /// normal), the frost share's bits, and whether the pieces carry their own colour.
    tiles: [u32; 4],
}

/// The most one buffer of a kit's rock holds: a map's rock is cut into parts of this size,
/// far under the largest buffer a device must allow (WebGPU's 256 MiB).
const PART_BYTES: u64 = 64 << 20;

/// A stretch of a baked mesh that fits one pair of buffers: its vertices, and its
/// triangles' indices (which count from the mesh's first vertex).
#[derive(Debug, Clone, PartialEq)]
struct Part {
    vertices: Range<usize>,
    indices: Range<usize>,
}

/// Cuts `mesh` into parts of at most `vertices` vertices and `indices` indices, in triangle
/// order: pieces follow one another, each over its own vertices, so a part is a stretch of
/// both lists. An error when a single triangle spans more vertices than a part holds.
fn parts(mesh: &RockMesh, vertices: usize, indices: usize) -> Result<Vec<Part>> {
    let mut out = Vec::new();
    let mut first = 0;
    // The part being gathered: its vertices from `from` up to `to`.
    let (mut from, mut to) = (usize::MAX, 0);
    for (t, triangle) in mesh.indices.chunks_exact(3).enumerate() {
        let lo = triangle.iter().copied().min().unwrap_or(0) as usize;
        let hi = triangle.iter().copied().max().unwrap_or(0) as usize + 1;
        anyhow::ensure!(
            hi <= mesh.vertices.len() && hi - lo <= vertices && indices >= 3,
            "a cliff kit triangle spans {} vertices, more than one buffer holds ({vertices})",
            hi - lo
        );
        let (grown_from, grown_to) = (from.min(lo), to.max(hi));
        if t > first && (grown_to - grown_from > vertices || (t - first + 1) * 3 > indices) {
            out.push(Part {
                vertices: from..to,
                indices: first * 3..t * 3,
            });
            first = t;
            (from, to) = (lo, hi);
        } else {
            (from, to) = (grown_from, grown_to);
        }
    }
    let end = mesh.indices.len() / 3;
    if end > first {
        out.push(Part {
            vertices: from..to,
            indices: first * 3..end * 3,
        });
    }
    Ok(out)
}

/// One part of a kit's rock on the GPU (the kit's uniforms shared by its parts).
struct GpuRockKit {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    group: wgpu::BindGroup,
    runs: Vec<CliffRun>,
    /// The index ranges the frame draws for the camera and into the sun's map.
    main: Vec<Range<u32>>,
    shadow: Vec<Range<u32>>,
}

/// The kits' rock on the GPU.
pub struct RocksGpu {
    kits: Vec<GpuRockKit>,
    forward: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    pub bytes: u64,
    /// Vertices held, over all parts.
    pub vertices: u64,
    /// Triangles the latest frame draws for the camera and into the sun's map.
    pub triangles: u64,
    pub shadow_triangles: u64,
}

/// Merges the runs `keep` admits into draw ranges, bridging short gaps.
fn ranges(runs: &[CliffRun], out: &mut Vec<Range<u32>>, keep: impl Fn(&CliffRun) -> bool) {
    out.clear();
    for run in runs.iter().filter(|r| keep(r)) {
        match out.last_mut() {
            Some(last) if run.indices.start - last.end <= BRIDGE_INDICES => {
                last.end = run.indices.end
            }
            _ => out.push(run.indices.clone()),
        }
    }
}

impl RocksGpu {
    /// Bakes and uploads `layout`, its pieces' models from `models` ([`models`], their
    /// textures' layers assigned); `tiles` are each kit's albedo and normal layers in the
    /// terrain's tile arrays, `terrain_layout` and `shader` the terrain's.
    pub fn new(
        device: &wgpu::Device,
        models: BTreeMap<String, PieceModel>,
        layout: &RockLayout,
        tiles: &[[u32; 2]],
        frame_layout: &wgpu::BindGroupLayout,
        terrain_layout: &wgpu::BindGroupLayout,
        shader: &wgpu::ShaderModule,
    ) -> Result<Option<Self>> {
        if layout.kits.iter().all(|k| k.pieces.is_empty()) {
            return Ok(None);
        }
        let _span = tracing::info_span!("rocks_upload").entered();
        let models: BTreeMap<String, Arc<PieceModel>> =
            models.into_iter().map(|(k, m)| (k, Arc::new(m))).collect();
        let mut models = |name: &str| models.get(name).cloned();
        let rock_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rock"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let mut bytes = 0;
        let mut held = 0u64;
        let mut kits = Vec::new();
        for (kit, tile) in layout.kits.iter().zip(tiles) {
            let mesh = bake(kit, &mut models);
            if mesh.indices.is_empty() {
                continue;
            }
            let rock = &kit.rock;
            let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("rock"),
                contents: bytemuck::bytes_of(&RockUniform {
                    params: [
                        1.0 / rock.tile.max(0.1),
                        1.0 / rock.band.max(0.1),
                        rock.roughness,
                        rock.paint_depth,
                    ],
                    tiles: [
                        tile[0],
                        tile[1],
                        rock.frost.to_bits(),
                        u32::from(coloured(&mesh)),
                    ],
                }),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rock"),
                layout: &rock_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                }],
            });
            // No buffer larger than the device allows: the mesh in parts, each its own.
            let room = PART_BYTES.min(device.limits().max_buffer_size);
            let cut = parts(
                &mesh,
                (room / std::mem::size_of::<RockVertex>() as u64) as usize,
                (room / 4) as usize,
            )?;
            tracing::info!(
                vertices = mesh.vertices.len(),
                triangles = mesh.indices.len() / 3,
                parts = cut.len(),
                "cliff kit rock"
            );
            held += mesh.vertices.len() as u64;
            for part in cut {
                let own = &mesh.vertices[part.vertices.clone()];
                let base = part.vertices.start as u32;
                let rebased: Vec<u32> = mesh.indices[part.indices]
                    .iter()
                    .map(|i| i - base)
                    .collect();
                let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("rock"),
                    contents: bytemuck::cast_slice(own),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("rock indices"),
                    contents: bytemuck::cast_slice(&rebased),
                    usage: wgpu::BufferUsages::INDEX,
                });
                bytes += vertices.size() + indices.size();
                let runs = runs_by(|i| Vec3::from(own[i as usize].position), &rebased);
                kits.push(GpuRockKit {
                    vertices,
                    indices,
                    group: group.clone(),
                    runs,
                    main: Vec::new(),
                    shadow: Vec::new(),
                });
            }
        }
        if kits.is_empty() {
            return Ok(None);
        }
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32, 4 => Float32,
            5 => Float32x3, 6 => Float32x2, 7 => Float32, 8 => Float32, 9 => Uint32
        ];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<RockVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        })];
        let forward_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rock"),
            bind_group_layouts: &[Some(frame_layout), Some(terrain_layout), Some(&rock_layout)],
            immediate_size: 0,
        });
        let forward = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rock"),
            layout: Some(&forward_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_rock"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            // Generated pieces are open shells (double-sided in their glTF): their insides
            // draw too, shaded as the side facing the eye.
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(targets::scene_depth(true)),
            multisample: targets::scene_multisample(false),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_rock"),
                compilation_options: Default::default(),
                targets: &targets::forward_targets(None, true),
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rock shadow"),
            bind_group_layouts: &[Some(frame_layout)],
            immediate_size: 0,
        });
        let shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rock shadow"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_rock_shadow"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(targets::shadow_depth()),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        Ok(Some(Self {
            kits,
            forward,
            shadow,
            bytes,
            vertices: held,
            triangles: 0,
            shadow_triangles: 0,
        }))
    }

    /// How many buffers' worth of rock it holds (a kit's rock in parts).
    pub fn parts(&self) -> usize {
        self.kits.len()
    }

    /// Chooses the runs the frame draws: those in the camera's view (`view`, its frustum
    /// planes), and with `sun` those whose shadow can fall into it.
    pub fn prepare(&mut self, view: &[Vec4; 6], sun: Option<(&[Vec4; 6], &CasterCull)>) {
        let _span = tracing::trace_span!("rocks_prepare").entered();
        let count = |r: &[Range<u32>]| r.iter().map(|r| u64::from(r.len() as u32 / 3)).sum::<u64>();
        self.triangles = 0;
        self.shadow_triangles = 0;
        for kit in &mut self.kits {
            ranges(&kit.runs, &mut kit.main, |r| box_visible(view, r.lo, r.hi));
            match sun {
                Some((planes, casters)) => ranges(&kit.runs, &mut kit.shadow, |r| {
                    let centre = (r.lo + r.hi) * 0.5;
                    box_visible(planes, r.lo, r.hi)
                        && casters.casts_into_view(centre.extend((r.hi - centre).length()))
                }),
                None => kit.shadow.clear(),
            }
            self.triangles += count(&kit.main);
            self.shadow_triangles += count(&kit.shadow);
        }
    }

    /// The rock in the camera's view; `terrain` is the terrain's bind group. The draw count.
    pub fn draw_forward<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        terrain: &'a wgpu::BindGroup,
    ) -> u32 {
        let mut draws = 0;
        for kit in self.kits.iter().filter(|k| !k.main.is_empty()) {
            if draws == 0 {
                pass.set_pipeline(&self.forward);
                pass.set_bind_group(1, terrain, &[]);
            }
            pass.set_bind_group(2, &kit.group, &[]);
            pass.set_vertex_buffer(0, kit.vertices.slice(..));
            pass.set_index_buffer(kit.indices.slice(..), wgpu::IndexFormat::Uint32);
            for range in &kit.main {
                pass.draw_indexed(range.clone(), 0, 0..1);
                draws += 1;
            }
        }
        draws
    }

    /// The rock whose shadow can reach the view, into the sun's map.
    pub fn draw_shadow<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) -> u32 {
        let mut draws = 0;
        for kit in self.kits.iter().filter(|k| !k.shadow.is_empty()) {
            if draws == 0 {
                pass.set_pipeline(&self.shadow);
            }
            pass.set_vertex_buffer(0, kit.vertices.slice(..));
            pass.set_index_buffer(kit.indices.slice(..), wgpu::IndexFormat::Uint32);
            for range in &kit.shadow {
                pass.draw_indexed(range.clone(), 0, 0..1);
                draws += 1;
            }
        }
        draws
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit quad facing +Z at the wall's face, from the top down one level, over x 0…4.
    fn slab() -> PieceModel {
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(0.0, -3.0, 0.0),
            Vec3::new(4.0, -3.0, 0.0),
            Vec3::new(2.0, 0.0, -2.0),
        ];
        PieceModel {
            normals: vec![Vec3::Z; positions.len()],
            colors: vec![Vec3::ONE; positions.len()],
            positions,
            indices: vec![0, 2, 1, 1, 2, 3],
            ..Default::default()
        }
    }

    fn rock() -> RockLook {
        RockLook {
            albedo: "a".into(),
            normal: None,
            band: 3.0,
            tile: 4.0,
            roughness: 0.8,
            paint_depth: 0.8,
            frost: 0.0,
            lip_sink: 0.0,
            lip_bite: 0.0,
        }
    }

    /// A mesh too large for one buffer is cut into parts that each fit, together drawing
    /// every triangle once over its own vertices; a triangle no part can hold is an error.
    #[test]
    fn a_large_mesh_is_cut_into_parts_that_fit() {
        // Ten pieces of five vertices and two triangles, one after another.
        let mut mesh = RockMesh::default();
        for piece in 0..10u32 {
            let base = piece * 5;
            mesh.vertices.extend((0..5).map(|i| RockVertex {
                position: [(base + i) as f32, 0.0, 0.0],
                ..Zeroable::zeroed()
            }));
            mesh.indices.extend([0, 2, 1, 1, 2, 4].map(|i| base + i));
        }
        let whole = parts(&mesh, 1000, 3000).unwrap();
        assert_eq!(
            whole,
            vec![Part {
                vertices: 0..50,
                indices: 0..60
            }]
        );
        for (vertices, indices) in [(12, 3000), (1000, 9), (5, 3)] {
            let cut = parts(&mesh, vertices, indices).unwrap();
            assert!(cut.len() > 1);
            let mut next = 0;
            for part in &cut {
                assert!(part.vertices.len() <= vertices && part.indices.len() <= indices);
                assert_eq!(part.indices.start, next, "every triangle, in order");
                next = part.indices.end;
                for &i in &mesh.indices[part.indices.clone()] {
                    assert!(part.vertices.contains(&(i as usize)));
                }
            }
            assert_eq!(next, mesh.indices.len());
        }
        assert!(
            parts(&mesh, 3, 3000).is_err(),
            "a triangle spans four vertices"
        );
    }

    /// A sheet round a corner of a fifteen-level wall: a few hundred vertices standing from
    /// inside the pieces above to inside those below, a little out from the edge line, its
    /// facets and their normals looking out over the drop.
    #[test]
    fn a_sheet_is_a_plain_face_between_the_pieces_above_and_below() {
        // Running +X with the drop on −Z, then +Z with the drop on +X.
        let path = RockPath {
            points: vec![Vec2::ZERO, Vec2::new(20.0, 0.0), Vec2::new(20.0, 20.0)],
            outward: vec![Vec2::NEG_Y, Vec2::new(1.0, -1.0), Vec2::X],
            top: vec![45.0; 3],
            drop: vec![45.0; 3],
        };
        let kit = RockKit {
            rock: rock(),
            paths: vec![path],
            pieces: Vec::new(),
            sheets: vec![RockSheet {
                path: 0,
                from: 0.0,
                to: 40.0,
                upper: 3.0,
                lower: 39.0,
                nominal: 45.0,
            }],
        };
        let mesh = bake(&kit, &mut |_| None);
        assert!((200..1000).contains(&mesh.vertices.len()));
        // How far a point stands out from the edge line, and the way out there.
        let out = |p: Vec3| {
            if p.z > 20.0 - p.x {
                (p.x - 20.0, Vec3::X)
            } else {
                (-p.z, Vec3::NEG_Z)
            }
        };
        let mut faces = 0;
        for v in &mesh.vertices {
            let p = Vec3::from(v.position);
            assert!((4.0..=44.0).contains(&p.y), "{p}");
            assert!((v.below - (45.0 - p.y)).abs() < 1e-3);
            let (depth, outward) = out(p);
            assert!((-0.61..=0.96).contains(&depth), "{p} stands {depth} out");
            // In the open (below the top pieces' feet, above the foot pieces' tops), away
            // from the corner: before the edge line, looking out.
            let open = p.y < 41.0 && p.y > 7.0;
            let straight = (p.x - 20.0).abs() > 2.0 || p.z > 2.0;
            if open && straight && p.x > 1.0 && p.z < 19.0 {
                assert!(depth > 0.04, "{p} stands {depth} out");
                assert!(Vec3::from(v.normal).dot(outward) > 0.5, "{p}");
                faces += 1;
            }
        }
        assert!(faces > 100);
        for t in mesh.indices.chunks_exact(3) {
            let [a, b, c] =
                [t[0], t[1], t[2]].map(|i| Vec3::from(mesh.vertices[i as usize].position));
            let centre = (a + b + c) / 3.0;
            let (depth, outward) = out(centre);
            let ends = centre.x < 1.0 || centre.z > 19.0;
            if depth > 0.04 && centre.y < 41.0 && centre.y > 7.0 && !ends {
                assert!(
                    (b - a).cross(c - a).dot(outward) > 0.0,
                    "a facet looks in at {centre}"
                );
            }
        }
    }

    /// A straight path bends a piece onto it: x along the path, scaled to fit, z out over
    /// the drop, y down by the real drop.
    #[test]
    fn pieces_bend_along_their_path_and_scale_to_the_drop() {
        let path = RockPath {
            points: vec![Vec2::new(10.0, 5.0), Vec2::new(10.0, 15.0)],
            // Running +Z, the drop lies on −X.
            outward: vec![Vec2::new(-1.0, 0.0); 2],
            top: vec![6.0; 2],
            drop: vec![3.3; 2],
        };
        let kit = RockKit {
            rock: rock(),
            paths: vec![path],
            pieces: vec![RockPiece {
                model: "slab".into(),
                length: 4.0,
                place: RockPlace::Bent {
                    path: 0,
                    from: 1.0,
                    to: 5.6,
                },
                offset: 0.0,
                height: 3.0,
                nominal: 3.0,
                plate: 0.0,
                vary: Vary::default(),
            }],
            sheets: Vec::new(),
        };
        let model = Arc::new(slab());
        let mesh = bake(&kit, &mut |_| Some(model.clone()));
        let p = |i: usize| Vec3::from(mesh.vertices[i].position);
        assert!((p(0) - Vec3::new(10.0, 6.0, 6.0)).length() < 1e-4);
        assert!(
            (p(1) - Vec3::new(10.0, 6.0, 10.6)).length() < 1e-4,
            "{}",
            p(1)
        );
        assert!((p(3).y - (6.0 - 3.3)).abs() < 1e-4, "y scales by the drop");
        assert!(
            (p(4) - Vec3::new(12.0, 6.0, 8.3)).length() < 1e-4,
            "−z is the plateau"
        );
        let n = Vec3::from(mesh.vertices[0].normal);
        assert!(
            (n - Vec3::NEG_X).length() < 1e-4,
            "the face faces the drop: {n}"
        );
        let at = Vec2::from(mesh.vertices[0].at);
        assert!(
            (at - Vec2::new(10.0 + GROUND_SAMPLE, 6.0)).length() < 1e-4,
            "ground read behind the edge"
        );
        assert_eq!(mesh.indices.len(), 6);
    }

    /// A corner's ground is read inside the plateau: both sides of an outer corner, the
    /// nearer side of an inner one.
    #[test]
    fn corners_read_their_ground_on_the_plateau() {
        use std::f32::consts::FRAC_PI_2;
        let outer = corner_ground(Vec2::new(-0.1, 0.2), -FRAC_PI_2);
        assert!(outer.x <= -GROUND_SAMPLE + 1e-5 && outer.y <= -GROUND_SAMPLE + 1e-5);
        let inner = corner_ground(Vec2::new(-1.5, 0.2), FRAC_PI_2);
        assert!(
            (inner - Vec2::new(-1.5, -GROUND_SAMPLE)).length() < 1e-5,
            "{inner}"
        );
        let behind = corner_ground(Vec2::new(-1.5, -1.5), FRAC_PI_2);
        assert_eq!(behind, Vec2::new(-1.5, -1.5));
    }
}
