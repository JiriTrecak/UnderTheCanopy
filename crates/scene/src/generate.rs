//! The world made from a map's blocks (D80, D125). Every map is built the same way: the
//! blocks give the levels, every drop between levels is a sheer wall from its top to its
//! foot in the biome's wall texture, the ground is the map's own paint, cell by cell, and
//! everything standing on it is placed by hand. Nothing is scattered, strewn or painted
//! by rule. The simulation never sees any of it; it reads the heights, water and closed
//! cells the blocks made (`Blocks::apply`).
//!
//! - **Ground**: the painted layers' weights (`terrain/paint.grid`, D188), for the map preview
//!   and the grass.
//! - **Walls**: a mesh along every steep drop, from contours of the heights between
//!   levels: a flat cap over the drop's steep cell, then straight down past its foot.
//! - **Water**: shallow and deep water side by side at one level, the surface under the
//!   banks.
//! - **Voids** fall into the biome's abyss.

use canopy_content::map::blocks::{BlockKind, Blocks, LEVEL_HEIGHT};
use canopy_content::map::{MAP_HALO, PaintLayer, TerrainData, UtcMap, grid::Grid, paint};
use canopy_render::dressing::{CliffMesh, CliffVertex, DressingDesc};
use canopy_render::environment::{BiomeConfig, BlockLook, CliffLook};
use canopy_render::terrain::rocks::{PLATE_TILT, RockLayout};
use canopy_render::terrain::{CapVertex, WallCaps};
use glam::{Vec2, Vec3};

mod kit;

// What counts as a cliff (D159): one set of rules every pass reads ([`steep`]). A drop
// across a cell edge of `WALL_STEP` makes a wall (`RAMP_STEP` beside a ramp, `SLOPE_STEP`
// on a hill); a wall stands as kit rock, or as the plain wall where no kit stands
// ([`cliffs`]); behind it, and only there, the ground drops as one sheer sheet, never
// higher than the wall's top before it ([`behind_walls`]); nothing else softens or moves
// the ground there, and elsewhere the ground is never steeper
// than `STEEPEST_GROUND` ([`ease_bare_ground`]). So no sheer ground shows with no rock
// before it, the terrain's shader taking every sheer triangle for that sheet.

/// The least drop across a cell edge that makes a wall: half a level, deeper than a
/// shallow water's bed lies under its bank (D141). Nothing beside one is softened.
const WALL_STEP: f32 = LEVEL_HEIGHT * 0.5;

/// The least drop beside a ramp that makes a wall: steeper than a ramp ever falls (a
/// level over eight cells at the most). Lower drops beside it slope instead.
const RAMP_STEP: f32 = LEVEL_HEIGHT * 0.14;

/// The least drop across a cell edge on a hill (D128) that makes a wall: steeper than its
/// flanks ever rise (`canopy_content::map::slope::FLANK`, a little more on a narrow hill), so
/// only the cliff a hill leans on stands on its cells, down to where the hill meets it.
const SLOPE_STEP: f32 = LEVEL_HEIGHT * 0.4;

/// The most the drawn ground rises across a cell edge where no wall stands, metres: no
/// triangle of it is then steeper than 60°, where the terrain's shader takes ground for
/// the sheer sheet behind a kit's rock (`BACKING_SLOPE` in `terrain.wgsl`). Ground a hill
/// and a sculpted shape steepen together past it is eased ([`ease_bare_ground`]).
const STEEPEST_GROUND: f32 = 1.2;

/// How low a drop a tail follows before it ends.
const TAIL_END: f32 = 0.25;

/// The most a tail's top falls in one of its metre steps. Ground falling faster beside a
/// wall's end is a hill's flank, not a cliff dying into it: the wall ends there, its last
/// piece against the flank, rather than a piece sheared down it.
const TAIL_FALL: f32 = 1.0;

/// Whether a drop is a wall's for the least drop `step` that makes one: the one test of
/// it, with a millimetre's slack so a drop of just that (a hill's 1.2 m against its cliff,
/// as the levels' floats store it) is one everywhere.
fn steep(drop: f32, step: f32) -> bool {
    drop >= step - 1e-3
}

// The rules agree with each other and with the hills' (D158): a hill's flank is never a
// wall (nor sheer: 85 cm a cell is 40°), a ramp's side is a wall where a hill's would not
// be, and a tail runs on only where no wall stands and stops before ground steep enough
// for one.
const _: () = {
    use canopy_content::map::slope::STEEPEST_FLANK;
    assert!(STEEPEST_FLANK < STEEPEST_GROUND);
    assert!(STEEPEST_GROUND <= SLOPE_STEP);
    assert!(STEEPEST_FLANK < SLOPE_STEP);
    assert!(SLOPE_STEP <= WALL_STEP);
    assert!(RAMP_STEP < SLOPE_STEP);
    assert!(TAIL_END < RAMP_STEP);
    assert!(TAIL_FALL < SLOPE_STEP);
    // A placed ramp (D160) falls gentler than a wall along its middle.
    use canopy_content::map::ramp::CELLS_PER_LEVEL;
    assert!(LEVEL_HEIGHT / (CELLS_PER_LEVEL as f32) < RAMP_STEP);
};

/// What the generator made: the map with its ground and the walls the renderer draws.
pub struct Generated {
    pub map: UtcMap,
    pub dressing: DressingDesc,
    /// The walls' tops, drawn as the ground ([`canopy_render::terrain::TerrainDesc::caps`]).
    pub caps: WallCaps,
    /// The cliff kits' pieces along the walls ([`canopy_render::terrain::TerrainDesc::rocks`]).
    pub rocks: Option<RockLayout>,
    /// The sculpted ground's offset per vertex (D122, centimetres) the ground was raised
    /// by, when the map has a shape: what units and scenery stand on too.
    pub surface: Option<Vec<i16>>,
    /// The ground per vertex before the walls sink behind them: what grass stands on.
    pub standing: Vec<f32>,
    /// Where cliff kit pieces stand: each covered wall's edge, so grass keeps back from
    /// the pieces' tops.
    pub lips: Vec<Lip>,
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What each cell is.
pub(crate) struct Cells {
    span: usize,
    pub(crate) kind: Vec<BlockKind>,
    /// Where the map's outlines run (D191): a rock kit's rocks take the seed of the
    /// stretch they stand along.
    pub(crate) stretches: canopy_content::map::outline::Stretches,
    /// The curves the ground's edges were drawn from (D191): every outline's and both edges
    /// of every river, as points with their direction. A rock kit's line follows them
    /// where a wall runs along one (D196).
    pub(crate) curves: Vec<(Vec2, Vec2)>,
    /// Where rivers fall (their courses' points on a waterfall, and how far their water
    /// reaches either side): no soft bank is laid there, the water's own sheet falls.
    pub(crate) falls: Vec<(Vec2, f32)>,
}

impl Cells {
    fn at(&self, wx: f32, wz: f32) -> Option<usize> {
        let halo = MAP_HALO as f32;
        let (x, z) = ((wx + halo).floor(), (wz + halo).floor());
        let span = self.span as f32;
        (x >= 0.0 && z >= 0.0 && x < span && z < span).then(|| z as usize * self.span + x as usize)
    }

    /// Whether vertex (`vx`, `vz`) is a corner of a ramp cell.
    fn by_ramp(&self, vx: usize, vz: usize) -> bool {
        self.by(vx, vz, |k| k == BlockKind::Ramp)
    }

    /// Whether vertex (`vx`, `vz`) is a corner of a ramp or a slope cell (D128): the walls
    /// beside them fall with them.
    fn by_sloped(&self, vx: usize, vz: usize) -> bool {
        self.by(vx, vz, BlockKind::sloped)
    }

    pub(crate) fn by(&self, vx: usize, vz: usize, kind: impl Fn(BlockKind) -> bool) -> bool {
        let span = self.span;
        (vz.saturating_sub(1)..=vz.min(span - 1)).any(|z| {
            (vx.saturating_sub(1)..=vx.min(span - 1)).any(|x| kind(self.kind[z * span + x]))
        })
    }

    /// Whether cell (`x`, `z`) is a slope's (D128): no wall stands on it.
    fn slope(&self, x: usize, z: usize) -> bool {
        x < self.span && z < self.span && self.kind[z * self.span + x] == BlockKind::Slope
    }
}

/// The map's heights, sampled.
struct Heights<'a> {
    bytes: &'a [u8],
    side: usize,
}

impl Heights<'_> {
    fn vertex(&self, x: usize, z: usize) -> f32 {
        let i = (z.min(self.side - 1) * self.side + x.min(self.side - 1)) * 4;
        f32::from_le_bytes([
            self.bytes[i],
            self.bytes[i + 1],
            self.bytes[i + 2],
            self.bytes[i + 3],
        ])
    }

    fn at(&self, wx: f32, wz: f32) -> f32 {
        let halo = MAP_HALO as f32;
        let (x, z) = ((wx + halo).max(0.0), (wz + halo).max(0.0));
        let (ix, iz) = (x.floor() as usize, z.floor() as usize);
        let (fx, fz) = (x - x.floor(), z - z.floor());
        let a = self.vertex(ix, iz);
        let b = self.vertex(ix + 1, iz);
        let c = self.vertex(ix, iz + 1);
        let d = self.vertex(ix + 1, iz + 1);
        a + (b - a) * fx + (c - a) * fz + (a - b - c + d) * fx * fz
    }
}

/// The world made from `map`'s blocks for `biome`, when the map has blocks and the biome
/// a `blocks` look.
pub fn generate(map: &UtcMap, biome: &BiomeConfig) -> Option<Generated> {
    let recipe = biome.blocks.as_ref()?;
    let terrain = &map.authoring.terrain;
    let blocks = Blocks::of(terrain)?.ok()?;
    let _span = tracing::info_span!("blocks_generate").entered();
    let span = terrain.span() as usize;
    let cells = classify(&blocks, span);
    let mut out = map.clone();
    ground(&mut out.authoring.terrain, &cells);
    let banks = soft_banks(
        &out.authoring.terrain,
        &cells,
        blocks.surface_offsets().as_deref(),
    );
    let shaped = shape(
        &mut out.authoring.terrain,
        &blocks,
        &cells,
        recipe,
        banks.as_deref(),
    );
    let terrain = &mut out.authoring.terrain;
    terrain.paint = painted_layers(terrain, biome);
    Some(Generated {
        map: out,
        dressing: DressingDesc {
            cliffs: shaped.cliffs,
        },
        caps: shaped.caps,
        rocks: shaped.rocks,
        surface: shaped.surface,
        standing: shaped.standing,
        lips: shaped.lips,
    })
}

/// What [`shape`] made of the ground.
struct Shaped {
    cliffs: Vec<CliffMesh>,
    caps: WallCaps,
    rocks: Option<RockLayout>,
    lips: Vec<Lip>,
    surface: Option<Vec<i16>>,
    standing: Vec<f32>,
    /// Per terrain cell, how high the top of the rock before its ground stands (−∞: none,
    /// [`cliffs`]).
    #[cfg_attr(not(test), expect(dead_code))]
    rock: Vec<f32>,
}

/// The ground's shape and the walls on it, in one pass from one decision (D159): the
/// abyss, the sculpted surface, the walls and where their rock stands ([`cliffs`]), the
/// drop behind that rock, under its top ([`behind_walls`], [`under_plates`]), and the
/// ground no wall stands on never sheer ([`ease_bare_ground`]).
fn shape(
    terrain: &mut canopy_content::map::TerrainData,
    blocks: &Blocks,
    cells: &Cells,
    recipe: &BlockLook,
    banks: Option<&[f32]>,
) -> Shaped {
    abyss(terrain, blocks, recipe);
    // The sculpted ground (D122) and the soft banks ([`soft_banks`]) over all of it: walls
    // are still found where the levels drop (`base`), and everything stands on the surface.
    let base = terrain.heights.0.clone();
    let mut surface = blocks.surface_offsets();
    if let Some(banks) = banks {
        let offsets = surface.get_or_insert_with(|| vec![0; banks.len()]);
        for (cm, &m) in offsets.iter_mut().zip(banks) {
            *cm = cm.saturating_add((m * 100.0).round() as i16);
        }
    }
    if let Some(offsets) = &surface {
        let bytes = &mut terrain.heights.0;
        for (i, &cm) in offsets.iter().enumerate() {
            if cm != 0 {
                let at = i * 4;
                let h =
                    f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
                        + f32::from(cm) / 100.0;
                bytes[at..at + 4].copy_from_slice(&h.to_le_bytes());
            }
        }
    }
    let vertices = terrain.vertices() as usize;
    let heights = Heights {
        bytes: &terrain.heights.0,
        side: vertices,
    };
    let levels = Heights {
        bytes: &base,
        side: vertices,
    };
    let mut standing: Vec<f32> = terrain
        .heights
        .0
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let (cliffs, mut caps, steep, rocks, lips, rock, rocky) =
        cliffs(&heights, &levels, cells, terrain.walls.as_ref(), recipe);
    let (lowered, mut walled) = behind_walls(&mut terrain.heights, &base, vertices, &steep);
    // Where no wall stands the ground is never sheer; the voids fall into the abyss.
    let span = vertices - 1;
    for z in 0..span {
        for x in 0..span {
            if cells.kind.get(z * cells.span + x) == Some(&BlockKind::Void) {
                for (cx, cz) in [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)] {
                    walled[cz * vertices + cx] = true;
                }
            }
        }
    }
    let eased = ease_bare_ground(&mut terrain.heights, &walled, vertices);
    // A rock kit's walls' tops: the ground as it stood, over all the walls' sinking and
    // the easing round it moved.
    ground_tops(
        &mut caps,
        &standing,
        &terrain.heights,
        &base,
        vertices,
        &steep,
        &rocky,
    );
    // What stood on ground the walls' sheets lowered, or the easing moved, follows it.
    for ((h, d), e) in standing.iter_mut().zip(lowered).zip(eased) {
        *h += e - d;
    }
    let (sunk, over) = under_plates(&mut terrain.heights, &lips, vertices);
    // The walls' tops sink with the ground round the plates, so no step shows at their
    // edges.
    for v in &mut caps.vertices {
        v.position[1] -= sample(&sunk, vertices, v.position[0], v.position[2]);
    }
    // What stands where kit pieces stand (grass, ground details) stands on their tops as
    // they lean back, never under them; elsewhere on the ground as it sinks round them.
    for ((h, &s), &o) in standing.iter_mut().zip(&sunk).zip(&over) {
        *h = if o.is_nan() {
            *h - (s - UNDER_PLATE).max(0.0) / PLATE_LEAN
        } else {
            *h + o
        };
    }
    Shaped {
        cliffs,
        caps,
        rocks,
        lips,
        surface,
        standing,
        rock,
    }
}

/// The triangles of the drawn ground (two a cell, split as the terrain's mesh is) steeper
/// than 60° (the shader's backing) that show with no rock before them: in a cell no
/// wall's rock stands before, or standing higher than that rock's top (past its own
/// [`ROCK_TOP`]); a void's cells (the abyss) aside. Zero, by [`shape`].
#[cfg(test)]
fn bare_sheer(heights: &Grid, rock: &[f32], void: &[bool], side: usize) -> Vec<(usize, usize)> {
    let read = |x: usize, z: usize| {
        let i = (z * side + x) * 4;
        let b = &heights.0[i..i + 4];
        f32::from_le_bytes([b[0], b[1], b[2], b[3]])
    };
    let span = side - 1;
    let mut out = Vec::new();
    for z in 0..span {
        for x in 0..span {
            if void[z * span + x] {
                continue;
            }
            let p = |cx: usize, cz: usize| Vec3::new(cx as f32, read(cx, cz), cz as f32);
            let (a, b, c, d) = (p(x, z), p(x + 1, z), p(x, z + 1), p(x + 1, z + 1));
            for [u, v, w] in [[a, c, b], [b, c, d]] {
                let n = (v - u).cross(w - u);
                let top = u.y.max(v.y).max(w.y);
                if n.y.abs() < 0.5 * n.length() && top > rock[z * span + x] + ROCK_TOP + 0.05 {
                    out.push((x, z));
                }
            }
        }
    }
    out
}

/// An edge cliff kit pieces stand on: its ends at the wall's top (x z), its way down,
/// and how far in behind it the pieces' tops reach (the wall's top and the grass stop
/// there).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lip {
    pub a: Vec2,
    pub b: Vec2,
    pub down: Vec2,
    pub reach: f32,
    /// On a tail (where a wall's drop gives out): no wall's top lies over the ground
    /// behind it.
    pub tail: bool,
}

impl Lip {
    /// Whether world point `p` lies behind the edge within `depth`.
    pub fn behind(&self, p: Vec2, depth: f32) -> bool {
        let along = (self.b - self.a).normalize_or_zero();
        let t = (p - self.a).dot(along);
        let back = (self.a - p).dot(self.down);
        (-0.5..=(self.b - self.a).length() + 0.5).contains(&t) && (-0.2..=depth).contains(&back)
    }

    /// The grid vertices (x, z in the terrain's grid, `side` per row) within `depth`
    /// behind the edge.
    pub fn vertices(&self, depth: f32, side: usize) -> impl Iterator<Item = usize> + '_ {
        let halo = MAP_HALO as f32;
        let lo = self.a.min(self.b) - Vec2::splat(depth + 1.0);
        let hi = self.a.max(self.b) + Vec2::splat(depth + 1.0);
        let range = move |l: f32, h: f32| {
            ((l + halo).floor().max(0.0) as usize)
                ..=((h + halo).ceil().max(0.0) as usize).min(side - 1)
        };
        range(lo.y, hi.y).flat_map(move |z| {
            range(lo.x, hi.x).filter_map(move |x| {
                let p = Vec2::new(x as f32 - halo, z as f32 - halo);
                self.behind(p, depth).then_some(z * side + x)
            })
        })
    }
}

/// How far below the plateau the drawn ground lies under a kit piece's top plate (the look
/// only), so it never pokes through the plate.
const UNDER_PLATE: f32 = 0.06;

/// What [`cliffs`] makes: the clean walls by look, their tops, the cells they cross, the
/// kits' pieces and the edges those stand on ([`Generated::lips`]).
type Walls = (
    Vec<CliffMesh>,
    WallCaps,
    Vec<SteepCell>,
    Option<RockLayout>,
    Vec<Lip>,
    Vec<f32>,
    Vec<bool>,
);

/// Marks the cells whose ground a wall's rock stands before (D159), with how high the
/// rock's top stands there: from its face back over its steep cell and the cells the
/// drop moves into ([`BACK`]), along it and a cell past each end. `rock` holds one top a
/// terrain cell (−∞: no rock), `span` a row.
fn mark_rock(rock: &mut [f32], span: usize, s: &Segment) {
    let halo = MAP_HALO as f32;
    let (a, b) = (s.face_at(0.0), s.face_at(1.0));
    let down = s.down.normalize_or_zero();
    let along = (b - a).normalize_or_zero();
    let length = (b - a).length();
    // A face mitred to a point (a corner's diagonal) is the corner's rock, as high as its
    // higher end.
    let top_at = |t: f32| {
        if length < 0.1 {
            s.top[0].max(s.top[1])
        } else {
            let u = (t / length).clamp(0.0, 1.0);
            s.top[0] + (s.top[1] - s.top[0]) * u
        }
    };
    let lo = a.min(b) - Vec2::splat(BACK + 1.0);
    let hi = a.max(b) + Vec2::splat(BACK + 1.0);
    let range = |l: f32, h: f32| {
        ((l + halo).floor().max(0.0) as usize)..((h + halo).ceil().max(0.0) as usize).min(span)
    };
    for z in range(lo.y, hi.y) {
        for x in range(lo.x, hi.x) {
            let c = Vec2::new(x as f32 + 0.5 - halo, z as f32 + 0.5 - halo);
            let t = (c - a).dot(along);
            let back = (a - c).dot(down);
            if (-1.0..=length + 1.0).contains(&t) && (0.0..=BACK).contains(&back) {
                let cell = &mut rock[z * span + x];
                *cell = cell.max(top_at(t));
            }
        }
    }
}

/// Under kit pieces whose plates reach in past their lips, and under a tail's pieces (no
/// wall's top covers the ground there), the drawn ground sinks a few centimetres (the
/// look only), so it never shows through the rock. Past the pieces it rises back over
/// [`PLATE_FADE`], so no step runs along the rim behind them.
/// With how far the sunk ground lies under the plateau per vertex, and how high over the
/// plateau the rock's top stands where pieces stand (NaN elsewhere).
fn under_plates(heights: &mut Grid, lips: &[Lip], side: usize) -> (Vec<f32>, Vec<f32>) {
    let halo = MAP_HALO as f32;
    let mut sink = vec![0.0f32; side * side];
    let mut over = vec![f32::NAN; side * side];
    for lip in lips.iter().filter(|l| !l.tail) {
        let plated = lip.reach > LIP;
        let depth = if plated { lip.reach + 1.0 } else { CORNER_TOP };
        let along = (lip.b - lip.a).normalize_or_zero();
        let length = (lip.b - lip.a).length();
        for i in lip.vertices(depth, side) {
            let p = Vec2::new((i % side) as f32 - halo, (i / side) as f32 - halo);
            let t = (p - lip.a).dot(along);
            if t < -0.5 || t > length + 0.5 {
                continue;
            }
            let back = (lip.a - p).dot(lip.down);
            let lean = if plated {
                PLATE_TILT * (back / depth).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let top = ROCK_TOP - lean;
            over[i] = if over[i].is_nan() {
                top
            } else {
                over[i].max(top)
            };
        }
    }
    for lip in lips.iter().filter(|l| l.reach > LIP || l.tail) {
        let depth = if lip.reach > LIP {
            lip.reach + 1.0
        } else {
            lip.reach
        };
        let along = (lip.b - lip.a).normalize_or_zero();
        let length = (lip.b - lip.a).length();
        let reach = depth + PLATE_FADE + 1.0;
        let lo = lip.a.min(lip.b) - Vec2::splat(reach);
        let hi = lip.a.max(lip.b) + Vec2::splat(reach);
        let range = |l: f32, h: f32| {
            ((l + halo).floor().max(0.0) as usize)
                ..=((h + halo).ceil().max(0.0) as usize).min(side - 1)
        };
        for z in range(lo.y, hi.y) {
            for x in range(lo.x, hi.x) {
                let p = Vec2::new(x as f32 - halo, z as f32 - halo);
                let t = (p - lip.a).dot(along);
                let back = (lip.a - p).dot(lip.down);
                if back < -0.2 {
                    continue;
                }
                let past_ends = (-0.5 - t).max(t - length - 0.5).max(0.0);
                let past_back = (back - depth).max(0.0);
                let f =
                    smoothstep(PLATE_FADE, 0.0, past_ends) * smoothstep(PLATE_FADE, 0.0, past_back);
                // Under a plate the ground leans back with it (`PLATE_TILT`), a little slower
                // than the shortest plate does, so it stays under the rock and meets its
                // back; past the plates' backs it rises again, over the longer ones' ends.
                let lean = if lip.reach > LIP {
                    PLATE_LEAN * PLATE_TILT * (back / depth).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let i = z * side + x;
                sink[i] = sink[i].max(f * (UNDER_PLATE + lean));
            }
        }
    }
    for (i, &s) in sink.iter().enumerate().filter(|(_, s)| **s > 0.0) {
        let at = i * 4;
        let h = f32::from_le_bytes([
            heights.0[at],
            heights.0[at + 1],
            heights.0[at + 2],
            heights.0[at + 3],
        ]) - s;
        heights.0[at..at + 4].copy_from_slice(&h.to_le_bytes());
    }
    (sink, over)
}

/// How high over the plateau a kit piece's top stands at its lip (its plate's own height,
/// and its lift at the most), metres: what stands on it stands this high, less its lean.
const ROCK_TOP: f32 = 0.1;

/// How far behind the edge a corner's piece, with no plate, keeps its top, metres.
const CORNER_TOP: f32 = 2.5;

/// A grid of per-vertex values (`side` per row, the map's halo included) at world (x, z),
/// bilinear.
fn sample(grid: &[f32], side: usize, x: f32, z: f32) -> f32 {
    let halo = MAP_HALO as f32;
    let (gx, gz) = (
        (x + halo).clamp(0.0, (side - 1) as f32),
        (z + halo).clamp(0.0, (side - 1) as f32),
    );
    let (x0, z0) = (gx.floor() as usize, gz.floor() as usize);
    let (x1, z1) = ((x0 + 1).min(side - 1), (z0 + 1).min(side - 1));
    let (fx, fz) = (gx - x0 as f32, gz - z0 as f32);
    let at = |x: usize, z: usize| grid.get(z * side + x).copied().unwrap_or(0.0);
    let top = at(x0, z0) + (at(x1, z0) - at(x0, z0)) * fx;
    let bottom = at(x0, z1) + (at(x1, z1) - at(x0, z1)) * fx;
    top + (bottom - top) * fz
}

/// Over how many metres the ground sunk under the kit's plates rises back to its level.
const PLATE_FADE: f32 = 2.5;

/// How fast the ground under the plates leans back, as a share of their own tilt
/// (`PLATE_TILT`): a little slower, so it stays under them and meets their backs.
const PLATE_LEAN: f32 = 0.6;

/// How many cells out from a rock kit's steep cells its tops follow the disturbed ground.
const TOP_REACH: usize = 6;
/// The most a cell's ground may rise across it to take a top where no wall of the kit falls
/// through it (a ramp's edge at its foot does; a cell another wall falls through does not).
const TOP_STEEPEST: f32 = 1.0;

/// A rock kit's walls' tops (D193): the ground as it stood before the walls sank it
/// (`standing`; `heights` are the sunk ones), cell by cell of the ground's own grid, drawn as
/// walls' tops are (`caps`), at exactly the height it stood (where it meets ground nothing
/// moved, the two are one surface). Every vertex has one height, so no corner cracks or gaps:
///
/// - a steep cell's high corners stand as they stood; its low corners beside one (on the
///   wall's face line) rise to that ground's height, the lower where two meet (a ramp's
///   head); its other low corners (past a diagonal wall's face) stay down, and the triangle
///   holding one is not drawn, so the top ends exactly on the face line;
/// - every other cell the sinking disturbed beside those walls, past their ends and round
///   their corners, stands as it stood.
///
/// So no dent shows where the kit's lip slabs are not drawn (they are the ground there), and
/// a wall's end runs out into the ground over the cell past it. A pieces kit's own tops lie
/// on its sunk ground, so its walls take none of this.
fn ground_tops(
    caps: &mut WallCaps,
    standing: &[f32],
    heights: &Grid,
    levels: &[u8],
    side: usize,
    cells: &[SteepCell],
    rocky: &[bool],
) {
    let span = side - 1;
    let read = |b: &[u8], i: usize| {
        f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
    };
    let corners_of = |x: usize, z: usize| {
        [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)]
            .map(|(cx, cz)| cz.min(side - 1) * side + cx.min(side - 1))
    };
    // Per vertex: the height a low corner on a face line rises to, and which low corners
    // stay down; per cell: whether a wall falls through it, and whether it is the kit's.
    let mut raised = vec![f32::INFINITY; side * side];
    let mut down = vec![false; side * side];
    let mut wall = vec![false; span * span];
    let mut own = vec![false; span * span];
    for (&((x, z), step), &rocky) in cells.iter().zip(rocky) {
        if x >= span || z >= span {
            continue;
        }
        wall[z * span + x] = true;
        if !rocky {
            continue;
        }
        own[z * span + x] = true;
        let corners = corners_of(x, z);
        let lowest = corners
            .iter()
            .map(|&i| read(levels, i))
            .fold(f32::MAX, f32::min);
        let high = |i: usize| steep(read(levels, i) - lowest, step);
        for k in 0..4 {
            let i = corners[k];
            if high(i) {
                continue;
            }
            let beside = [corners[(k + 1) % 4], corners[(k + 3) % 4]]
                .into_iter()
                .filter(|&n| high(n))
                .map(|n| standing[n])
                .fold(f32::INFINITY, f32::min);
            if beside.is_finite() {
                raised[i] = raised[i].min(beside);
            } else {
                down[i] = true;
            }
        }
    }
    let halo = MAP_HALO as f32;
    let disturbed = |cx: usize, cz: usize| {
        [(cx, cz), (cx + 1, cz), (cx, cz + 1), (cx + 1, cz + 1)]
            .iter()
            .any(|&(vx, vz)| {
                let i = vz * side + vx;
                standing[i] - read(&heights.0, i) > 0.01
            })
    };
    // Out from the kit's steep cells through the ground their sinking disturbed, a few
    // cells at most (ground eased for its own steepness further off stays eased).
    let mut reach = vec![u8::MAX; span * span];
    let mut queue: std::collections::VecDeque<(usize, usize)> = std::collections::VecDeque::new();
    for (&((x, z), _), &rocky) in cells.iter().zip(rocky) {
        if rocky && x < span && z < span && reach[z * span + x] != 0 {
            reach[z * span + x] = 0;
            queue.push_back((x, z));
        }
    }
    let mut order: Vec<(usize, usize)> = Vec::new();
    while let Some((x, z)) = queue.pop_front() {
        order.push((x, z));
        let depth = reach[z * span + x];
        if depth as usize >= TOP_REACH {
            continue;
        }
        for nz in z.saturating_sub(1)..=(z + 1).min(span - 1) {
            for nx in x.saturating_sub(1)..=(x + 1).min(span - 1) {
                let n = nz * span + nx;
                if reach[n] != u8::MAX || (wall[n] && !own[n]) || !disturbed(nx, nz) {
                    continue;
                }
                reach[n] = depth + 1;
                queue.push_back((nx, nz));
            }
        }
    }
    {
        {
            for (cx, cz) in order {
                let cell = cz * span + cx;
                // In the ground's own order: (x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1).
                let corners = [(cx, cz), (cx + 1, cz), (cx, cz + 1), (cx + 1, cz + 1)]
                    .map(|(vx, vz)| (vx, vz, vz * side + vx));
                // A corner's height, or none where it stays down (the kit's own cells only).
                let top = |i: usize| {
                    if raised[i].is_finite() {
                        Some(raised[i])
                    } else if own[cell] && down[i] && !raised[i].is_finite() {
                        None
                    } else {
                        Some(standing[i])
                    }
                };
                let tops = corners.map(|(_, _, i)| top(i));
                if !own[cell] {
                    let (low, high) = tops
                        .iter()
                        .flatten()
                        .fold((f32::MAX, f32::MIN), |(l, h), &t| (l.min(t), h.max(t)));
                    if high - low > TOP_STEEPEST {
                        continue;
                    }
                }
                let missing: Vec<usize> = (0..4).filter(|&k| tops[k].is_none()).collect();
                // All four: the ground's own split; one down: the triangle of the other three.
                let triangles: &[[usize; 3]] = match missing.as_slice() {
                    [] => &[[0, 2, 1], [1, 2, 3]],
                    [0] => &[[1, 2, 3]],
                    [1] => &[[0, 2, 3]],
                    [2] => &[[0, 3, 1]],
                    [3] => &[[0, 2, 1]],
                    _ => &[],
                };
                if triangles.is_empty() {
                    continue;
                }
                let first = caps.vertices.len() as u32;
                for (k, (vx, vz, _)) in corners.into_iter().enumerate() {
                    let (wx, wz) = (vx as f32 - halo, vz as f32 - halo);
                    caps.vertices.push(CapVertex {
                        position: [wx, tops[k].unwrap_or(0.0), wz],
                        sample: [wx, wz],
                    });
                }
                for t in triangles {
                    caps.indices.extend(t.iter().map(|&k| first + k as u32));
                }
            }
        }
    }
}

/// A cell a wall crosses (x, z in the terrain's grid) and the drop that made it a wall.
type SteepCell = ((usize, usize), f32);

/// The drop moves one cell inward behind every wall (the look only): each steep cell's
/// high corners sink to its low corners' height, so the ground slopes down only in the
/// cell behind, under the wall's top, and no triangle of the ground (whichever way its
/// cell is split) reaches out past the cells' edge in front of the wall (D125). `levels`
/// tells high corners from low ones; the drawn heights `heights` sink. The water keeps
/// its level (D141): where the ground sinks under it, its surface reaches on in under
/// the wall's top, which hides it, so it meets the wall with no gap.
///
/// The sheet falls from the ground round each sunk corner, which stands no higher than the
/// wall's top there (the corner's own height before it sank, D159): where the ground rises
/// inland faster than the wall's top (a tilted or sculpted plateau, a hill's end), the
/// sheet would stand up past the rock before it. Ground of a higher level beside it is
/// another wall's. Returns how far that lowered each vertex, and which vertices are a
/// wall's (its steep cell's corners and the ground bounding its sheet).
fn behind_walls(
    heights: &mut Grid,
    levels: &[u8],
    side: usize,
    cells: &[SteepCell],
) -> (Vec<f32>, Vec<bool>) {
    let read = |b: &[u8], i: usize| {
        f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
    };
    let drawn: Vec<f32> = (0..side * side).map(|i| read(&heights.0, i)).collect();
    let mut sunk = drawn.clone();
    let mut walled = vec![false; side * side];
    // Each top corner a wall sinks to its floor: the corner, its floor, its level, the
    // least drop of its wall, the wall's top there, and the way in from the drop.
    struct Sink {
        i: usize,
        floor: f32,
        level: f32,
        step: f32,
        top: f32,
        inward: (i32, i32),
    }
    let mut sinks: Vec<Sink> = Vec::new();
    for &((x, z), step) in cells {
        let corners = [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)]
            .map(|(cx, cz)| cz.min(side - 1) * side + cx.min(side - 1));
        let lowest = corners
            .iter()
            .map(|&i| read(levels, i))
            .fold(f32::MAX, f32::min);
        let highest = corners
            .iter()
            .map(|&i| read(levels, i))
            .fold(f32::MIN, f32::max);
        let high = |i: usize| steep(read(levels, i) - lowest, step);
        let floor = corners
            .iter()
            .filter(|&&i| !high(i))
            .map(|&i| drawn[i])
            .fold(f32::MIN, f32::max);
        // The wall's top over this cell at a level: no higher than its lowest top corner
        // of that level (its cap runs between the edges' high corners).
        let top = |level: f32| {
            corners
                .iter()
                .filter(|&&i| high(i) && !steep((read(levels, i) - level).abs(), step))
                .map(|&i| drawn[i])
                .fold(f32::MAX, f32::min)
        };
        // The way in from the drop: from the low corners to the high ones, to the
        // nearest of the eight directions.
        let at = |i: usize| Vec2::new((i % side) as f32, (i / side) as f32);
        let (mut highs, mut lows) = (Vec2::ZERO, Vec2::ZERO);
        let (mut nh, mut nl) = (0.0, 0.0);
        for &i in &corners {
            if high(i) {
                highs += at(i);
                nh += 1.0;
            } else {
                lows += at(i);
                nl += 1.0;
            }
        }
        let way = (highs / f32::max(nh, 1.0) - lows / f32::max(nl, 1.0)).normalize_or_zero();
        let snap = |v: f32| {
            if v > 0.38 {
                1
            } else if v < -0.38 {
                -1
            } else {
                0
            }
        };
        let inward = (snap(way.x), snap(way.y));
        for &i in &corners {
            walled[i] = true;
        }
        for k in 0..4 {
            let i = corners[k];
            if !high(i) {
                continue;
            }
            // Where three heights meet (a T), a middle corner with no drop beside it
            // is the ground at the higher wall's foot, not a wall's top: it stays, a
            // touch under the lower wall's rock.
            let level = read(levels, i);
            let dropping = [corners[(k + 1) % 4], corners[(k + 3) % 4]]
                .iter()
                .any(|&n| steep(level - read(levels, n), step));
            if level > highest - step || dropping {
                sinks.push(Sink {
                    i,
                    floor,
                    level,
                    step,
                    top: top(level),
                    inward,
                });
            } else {
                sunk[i] = sunk[i].min(drawn[i] - UNDER_PLATE);
            }
        }
    }
    // The sheet falls a cell further in than the steep cell, behind the pieces' feet
    // however far back they stand: the ground of its own level a cell in from each top
    // corner of a wall along the cells sinks with it.
    let mut sinking = vec![false; side * side];
    for s in &sinks {
        sinking[s.i] = true;
    }
    let mut deeper: Vec<Sink> = Vec::new();
    for s in &sinks {
        let (cx, cz) = ((s.i % side) as i32, (s.i / side) as i32);
        // Along the cells only: along a diagonal the steep cell already reaches a diagonal
        // back, and a cell more would stand past the plates' ragged backs, seen from above.
        let steps: &[(i32, i32)] = match s.inward {
            (dx, 0) if dx != 0 => &[(dx, 0)][..],
            (0, dz) if dz != 0 => &[(0, dz)][..],
            _ => &[],
        };
        for &(dx, dz) in steps {
            let (x, z) = (cx + dx, cz + dz);
            if x < 0 || z < 0 || x >= side as i32 || z >= side as i32 {
                continue;
            }
            let n = z as usize * side + x as usize;
            // Only the plateau's own ground, at its very level: never into a hill's flank.
            if !sinking[n] && (read(levels, n) - s.level).abs() < 0.05 {
                sinking[n] = true;
                deeper.push(Sink { i: n, ..*s });
            }
        }
    }
    sinks.extend(deeper);
    // A floor never lies under lower ground beside it that is no wall's (a hill beside a
    // wall's end): the sheet's side would stand open towards that ground.
    let mut floor = vec![f32::INFINITY; side * side];
    for s in &sinks {
        floor[s.i] = floor[s.i].min(s.floor);
    }
    for s in &sinks {
        let (cx, cz) = (s.i % side, s.i / side);
        for nz in cz.saturating_sub(1)..=(cz + 1).min(side - 1) {
            for nx in cx.saturating_sub(1)..=(cx + 1).min(side - 1) {
                let n = nz * side + nx;
                if !sinking[n] && steep(s.level - read(levels, n), s.step) {
                    floor[s.i] = floor[s.i].max(drawn[n]);
                }
            }
        }
    }
    let mut limit = vec![f32::INFINITY; side * side];
    let mut bound = vec![f32::NEG_INFINITY; side * side];
    for s in &sinks {
        let (cx, cz) = (s.i % side, s.i / side);
        sunk[s.i] = sunk[s.i].min(floor[s.i].min(drawn[s.i]));
        // The ground round it on its own level bounds the sheet: no higher than the wall's
        // top beside it (the highest of the tops round it, so a ramp's side keeps its fall).
        for nz in cz.saturating_sub(1)..=(cz + 1).min(side - 1) {
            for nx in cx.saturating_sub(1)..=(cx + 1).min(side - 1) {
                let n = nz * side + nx;
                walled[n] = true;
                if !sinking[n] && !steep(read(levels, n) - s.level, s.step) {
                    bound[n] = bound[n].max(drawn[s.i].min(s.top));
                }
            }
        }
    }
    for (l, b) in limit.iter_mut().zip(&bound) {
        if *b > f32::NEG_INFINITY {
            *l = *b;
        }
    }
    let lowered = sunk
        .iter_mut()
        .zip(&limit)
        .map(|(h, &l)| {
            let by = (*h - l).max(0.0);
            *h -= by;
            by
        })
        .collect();
    *heights = Grid(sunk.iter().flat_map(|v| v.to_le_bytes()).collect());
    (lowered, walled)
}

/// Eases the drawn ground (the look only) no wall stands on (`walled`: its steep cells and
/// sheets, and the voids, stay as they are) wherever it rises more than
/// [`STEEPEST_GROUND`] across a cell edge, as where a hill's flank and a sculpted tilt
/// steepen together: a free vertex beside a fixed one comes to within that of it, two free
/// ones meet halfway. Returns how far each vertex moved.
fn ease_bare_ground(heights: &mut Grid, walled: &[bool], side: usize) -> Vec<f32> {
    let _span = tracing::info_span!("blocks_ease_ground").entered();
    let start: Vec<f32> = heights
        .0
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let mut h = start.clone();
    // Each pass settles every edge in a fixed order; a change reaches a cell or two a pass.
    for _ in 0..64 {
        let mut moved = false;
        for i in 0..side * side {
            let (x, z) = (i % side, i / side);
            for j in [
                (x + 1 < side).then(|| i + 1),
                (z + 1 < side).then(|| i + side),
            ]
            .into_iter()
            .flatten()
            {
                let excess = (h[i] - h[j]).abs() - STEEPEST_GROUND;
                if excess <= 1e-4 || (walled[i] && walled[j]) {
                    continue;
                }
                let (high, low) = if h[i] > h[j] { (i, j) } else { (j, i) };
                let (down, up) = match (walled[high], walled[low]) {
                    (true, _) => (0.0, excess),
                    (_, true) => (excess, 0.0),
                    _ => (excess * 0.5, excess * 0.5),
                };
                h[high] -= down;
                h[low] += up;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    *heights = Grid(h.iter().flat_map(|v| v.to_le_bytes()).collect());
    h.iter().zip(&start).map(|(a, b)| a - b).collect()
}

/// The voids fall away (the look only: the simulation keeps the void's low ground): every
/// vertex inside one sinks to the abyss's floor under the rim of its nearest ledge, so the
/// ledges' faces drop into it ([`cliffs`]) and `scene_out` fades all of it into the
/// abyss's colour.
fn abyss(terrain: &mut canopy_content::map::TerrainData, blocks: &Blocks, recipe: &BlockLook) {
    let heights: Vec<f32> = terrain
        .heights
        .0
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let Some(abyss) = blocks.abyss(&heights) else {
        return;
    };
    let mut bytes = std::mem::take(&mut terrain.heights.0);
    let mut water = std::mem::take(&mut terrain.water_heights.0);
    for (i, &state) in abyss.state.iter().enumerate() {
        if state == canopy_content::map::blocks::Abyss::INSIDE {
            let h = abyss.rim[i] - recipe.abyss.depth;
            bytes[i * 4..i * 4 + 4].copy_from_slice(&h.to_le_bytes());
            // Dry: the water's surface stays under the sunken floor.
            let w = f32::from_le_bytes([
                water[i * 4],
                water[i * 4 + 1],
                water[i * 4 + 2],
                water[i * 4 + 3],
            ])
            .min(h - 1.0);
            water[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
    }
    terrain.heights = Grid(bytes);
    terrain.water_heights = Grid(water);
}

/// What each cell is: its block's kind, or what a placed ramp makes of it (D160): its
/// middle a ramp's, its spill a hill's, so its walls and ground follow the rules every
/// ramp and hill does.
/// Every outline's curve and both edges of every river, sampled at most a quarter metre
/// apart, each point with its direction.
/// Points of drawn curves with their direction, and waterfalls' points with their reach.
type Drawn = (Vec<(Vec2, Vec2)>, Vec<(Vec2, f32)>);

fn drawn_curves(blocks: &Blocks) -> Drawn {
    let v = |p: [f64; 2]| Vec2::new(p[0] as f32, p[1] as f32);
    let mut out = Vec::new();
    let mut falls = Vec::new();
    for o in &blocks.outlines {
        let curve = o.curve();
        let n = curve.len();
        for k in 0..n {
            let (prev, next) = (v(curve[(k + n - 1) % n].p), v(curve[(k + 1) % n].p));
            let tangent = (next - prev).normalize_or_zero();
            if tangent != Vec2::ZERO {
                out.push((v(curve[k].p), tangent));
            }
        }
    }
    for river in &blocks.curves.rivers {
        for reach in river.course() {
            let along = v(reach.dir);
            let (p, half) = (v(reach.p), reach.half as f32);
            if reach.falls {
                falls.push((p, half));
            }
            if along != Vec2::ZERO && half > 0.0 {
                out.push((p + along.perp() * half, along));
                out.push((p - along.perp() * half, along));
            }
        }
    }
    (out, falls)
}

pub(crate) fn classify(blocks: &Blocks, span: usize) -> Cells {
    let (curves, falls) = drawn_curves(blocks);
    let ramps = blocks.ramp_ground();
    let mut kind = Vec::with_capacity(span * span);
    for cz in 0..span {
        for cx in 0..span {
            let own = blocks.kind(cx as i32, cz as i32);
            let laid = ramps.as_ref().and_then(|g| g.kind(cx as i32, cz as i32));
            kind.push(laid.unwrap_or(own));
        }
    }
    Cells {
        span,
        kind,
        stretches: canopy_content::map::outline::Stretches::new(&blocks.outlines),
        curves,
        falls,
    }
}

fn floats(values: impl Iterator<Item = f32>) -> Grid {
    Grid(values.flat_map(f32::to_le_bytes).collect())
}

/// The map's ground: its heights and water as the blocks made them, the water levelled and
/// lying under its banks, and ramps' low sides sloping.
fn ground(terrain: &mut canopy_content::map::TerrainData, cells: &Cells) {
    let side = terrain.vertices() as usize;
    // Shallow and deep water side by side lie at one level (the higher), so no step runs
    // along the surface where they meet; and the surface reaches in under the banks round
    // it, where the ground hides it, so it meets every wall and bank without a gap.
    {
        let read = |b: &[u8], i: usize| {
            f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
        };
        let n = side * side;
        let ground: Vec<f32> = (0..n).map(|i| read(&terrain.heights.0, i)).collect();
        let mut water: Vec<f32> = (0..n).map(|i| read(&terrain.water_heights.0, i)).collect();
        let wet: Vec<bool> = (0..n).map(|i| water[i] > ground[i] + 0.05).collect();
        // A river's surface slopes along it (D191): its vertices keep their own level.
        let span = side - 1;
        let flowing: Vec<bool> =
            if terrain.curves.rivers.is_empty() || terrain.water_flow.0.len() != span * span * 4 {
                vec![false; n]
            } else {
                let still = |cx: usize, cz: usize| {
                    let k = (cz.min(span - 1) * span + cx.min(span - 1)) * 4;
                    terrain.water_flow.0[k..k + 3] == [128, 128, 0]
                };
                (0..n)
                    .map(|i| {
                        let (x, z) = (i % side, i / side);
                        let (x0, z0) = (x.saturating_sub(1), z.saturating_sub(1));
                        !(still(x0, z0) && still(x, z0) && still(x0, z) && still(x, z))
                    })
                    .collect()
            };
        let neighbours = |i: usize| {
            let (x, z) = ((i % side) as i32, (i / side) as i32);
            [
                (1i32, 0i32),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, -1),
                (1, -1),
                (-1, 1),
            ]
            .into_iter()
            .filter_map(move |(dx, dz)| {
                let (nx, nz) = (x + dx, z + dz);
                (nx >= 0 && nz >= 0 && nx < side as i32 && nz < side as i32)
                    .then(|| nz as usize * side + nx as usize)
            })
        };
        for _ in 0..4 {
            let prev = water.clone();
            for i in (0..n).filter(|&i| wet[i] && !flowing[i]) {
                for j in neighbours(i).take(4) {
                    if wet[j] && prev[j] > water[i] && prev[j] - water[i] < 0.5 {
                        water[i] = prev[j];
                    }
                }
            }
        }
        // Only under ground clearly above the level, which hides it: over ground at or
        // near the level a raised vertex lifted whole cells of surface over the bank in
        // cell steps. The renderer lays its surface on the water's plane from the wet
        // vertices anyway (`canopy_render::water::medium`); there the ground's own
        // meeting with that plane is the waterline.
        for _ in 0..2 {
            let prev = water.clone();
            for i in (0..n).filter(|&i| !wet[i]) {
                if let Some(level) = neighbours(i)
                    .filter(|&j| prev[j] > ground[j] + 0.05 || wet[j])
                    .map(|j| prev[j])
                    .reduce(f32::max)
                    && level > water[i]
                    && ground[i] > level + 0.3
                {
                    water[i] = level;
                }
            }
        }
        terrain.water_heights = Grid(water.iter().flat_map(|v| v.to_le_bytes()).collect());
    }
    // Beside a ramp, where the drop is too low for a wall, the ground slopes instead of
    // stepping cell by cell down a diagonal side (the look only, as above).
    {
        let read = |bytes: &[u8], i: usize| {
            f32::from_le_bytes([
                bytes[i * 4],
                bytes[i * 4 + 1],
                bytes[i * 4 + 2],
                bytes[i * 4 + 3],
            ])
        };
        let src: Vec<f32> = (0..side * side)
            .map(|i| read(&terrain.heights.0, i))
            .collect();
        let soft: Vec<bool> = (0..side * side)
            .map(|i| {
                let (vx, vz) = (i % side, i / side);
                if !cells.by_ramp(vx, vz)
                    && !(vx > 0 && cells.by_ramp(vx - 1, vz))
                    && !(vz > 0 && cells.by_ramp(vx, vz - 1))
                    && !cells.by_ramp(vx + 1, vz)
                    && !cells.by_ramp(vx, vz + 1)
                {
                    return false;
                }
                let mut most = 0.0f32;
                for z in vz.saturating_sub(1)..=(vz + 1).min(side - 1) {
                    for x in vx.saturating_sub(1)..=(vx + 1).min(side - 1) {
                        most = most.max((src[z * side + x] - src[i]).abs());
                    }
                }
                most > 0.01 && most < RAMP_STEP
            })
            .collect();
        let mut h = src;
        for _ in 0..2 {
            let prev = h.clone();
            for i in (0..side * side).filter(|&i| soft[i]) {
                let (vx, vz) = (i % side, i / side);
                let (mut sum, mut n) = (0.0, 0.0);
                for z in vz.saturating_sub(1)..=(vz + 1).min(side - 1) {
                    for x in vx.saturating_sub(1)..=(vx + 1).min(side - 1) {
                        sum += prev[z * side + x];
                        n += 1.0;
                    }
                }
                h[i] = sum / n;
            }
        }
        terrain.heights = Grid(h.iter().flat_map(|v| v.to_le_bytes()).collect());
    }
    terrain.grass = floats(std::iter::repeat_n(0.0, side * side));
    terrain.rock = floats(std::iter::repeat_n(0.0, side * side));
    terrain.shade = None;
}

/// How steeply a soft bank falls at its curve at the most, metres per metre, and how far
/// either side of the curve it keeps one slope: past every vertex of the triangles the
/// curve crosses (a cell's diagonal), so the drawn ground, linear between its vertices,
/// crosses its anchor (a shore's water surface) where the curve runs, not where the cells
/// end. Gentler where the step is lower; beyond, the high side levels off and the low side
/// falls on at the steepest slope.
const BANK_SLOPE: f32 = 0.5;
const BANK_LINEAR: f32 = 1.5;

/// How far either side of a curve its bank may reach, metres.
const BANK_REACH: f32 = 4.0;

/// How far either side of a curve the cells are read to tell its sides apart: past the half
/// metre the cells may lie off the curve (D191).
const BANK_SIDE: f32 = 1.0;

/// How far either side of a curve the ground is read for the heights its bank runs between:
/// past the metre the vertex rule gives the higher side (D191), short of the next step.
const BANK_READ: [f32; 3] = [1.5, 2.0, 2.5];

/// How far past a step's two heights a vertex's ground may lie and still be part of it.
const BANK_PART: f32 = 0.05;

/// A point of a soft step: on the curve, the way to its low side, the height the drawn
/// ground passes through on the curve (a shore's water surface; halfway between two beds),
/// and the heights either side.
#[derive(Clone, Copy)]
struct BankSample {
    p: Vec2,
    down: Vec2,
    anchor: f32,
    low: f32,
    high: f32,
}

/// The soft banks (D196): where a lake's or river's curve divides water from walkable ground,
/// or shallower water from deeper, with a step lower than a wall, the drawn ground falls
/// across the step along the curve itself, at [`BANK_SLOPE`] through it, instead of along
/// the cells' edges: a shore crosses the water's surface on the curve, a shelf's edge in a
/// lake runs where its outline does. Per terrain vertex the metres it moves (`None` where
/// nothing moves), over the sculpted shape (`sculpt`); the simulation's ground is the cells'
/// as before, and these join the sculpted shape units and scenery stand on.
///
/// Every outline's curve and every river's two edges are candidates; a stretch counts where
/// the cells differ either side of it (so an outline buried under another counts nowhere),
/// neither side is closed, and one side is water: steps a wall ([`WALL_STEP`]) or more keep
/// their walls and their rock.
fn soft_banks(
    terrain: &canopy_content::map::TerrainData,
    cells: &Cells,
    sculpt: Option<&[i16]>,
) -> Option<Vec<f32>> {
    if cells.curves.is_empty() {
        return None;
    }
    let _span = tracing::info_span!("soft_banks").entered();
    let side = terrain.vertices() as usize;
    // The ground as drawn: the sculpted shape (D122) over the cells' heights, so a step the
    // shape smooths away is none, and one it makes is.
    let drawn: Option<Vec<u8>> = sculpt.map(|offsets| {
        terrain
            .heights
            .0
            .chunks_exact(4)
            .zip(offsets)
            .flat_map(|(b, &cm)| {
                (f32::from_le_bytes([b[0], b[1], b[2], b[3]]) + f32::from(cm) / 100.0).to_le_bytes()
            })
            .collect()
    });
    let heights = Heights {
        bytes: drawn.as_deref().unwrap_or(&terrain.heights.0),
        side,
    };
    let water = Heights {
        bytes: &terrain.water_heights.0,
        side,
    };
    let kind = |p: Vec2| cells.at(p.x, p.y).map(|i| cells.kind[i]);
    let mut banks: Vec<BankSample> = Vec::new();
    // A point `p` of a curve running across `normal`.
    let mut consider = |p: Vec2, normal: Vec2| {
        let (Some(a), Some(b)) = (kind(p + normal * BANK_SIDE), kind(p - normal * BANK_SIDE))
        else {
            return;
        };
        if a.closed() || b.closed() || !(a.water() || b.water()) {
            return;
        }
        // A waterfall's banks: the water's own sheet falls there, no bank is laid.
        if cells
            .falls
            .iter()
            .any(|&(f, half)| (f - p).length() < half + BANK_REACH)
        {
            return;
        }
        // No step across it here (a curve under another, a lake's outline inside a shelf
        // laid over it): nothing to follow.
        let (pa, pb) = (p + normal * BANK_SIDE, p - normal * BANK_SIDE);
        if a == b && (heights.at(pa.x, pa.y) - heights.at(pb.x, pb.y)).abs() < 0.05 {
            return;
        }
        // Each side's ground a little way out: the higher side's highest, the lower's
        // lowest, and the water's highest surface.
        let read = |way: Vec2| {
            let (mut lo, mut hi, mut surface) = (f32::MAX, f32::MIN, f32::MIN);
            for d in BANK_READ {
                let q = p + way * d;
                let (h, w) = (heights.at(q.x, q.y), water.at(q.x, q.y));
                lo = lo.min(h);
                hi = hi.max(h);
                if w > h + 0.05 {
                    surface = surface.max(w);
                }
            }
            (lo, hi, surface)
        };
        let (on_a, on_b) = (read(normal), read(-normal));
        let (down, low, high) = if on_a.0 < on_b.0 {
            (normal, on_a.0, on_b.1)
        } else {
            (-normal, on_b.0, on_a.1)
        };
        if high - low < 0.05 || steep(high - low, WALL_STEP) {
            return;
        }
        let anchor = if a.water() && b.water() {
            (high + low) * 0.5
        } else {
            // A shore: through the water's surface, which must lie between the two.
            let surface = on_a.2.max(on_b.2);
            if surface <= low || surface >= high {
                return;
            }
            surface
        };
        banks.push(BankSample {
            p,
            down,
            anchor,
            low,
            high,
        });
    };
    for &(p, tangent) in &cells.curves {
        consider(p, tangent.perp());
    }
    if banks.is_empty() {
        return None;
    }
    // Each vertex near a bank takes the nearest bank point whose step it is part of (its
    // ground between the step's two heights: an islet's top never takes the edge of a shelf
    // beside it); never one beside a ramp or a slope, whose ground has its own rules.
    let halo = MAP_HALO as f32;
    let mut nearest: Vec<(f32, usize)> = vec![(f32::MAX, usize::MAX); side * side];
    let reach = BANK_REACH.ceil() as i64;
    for (k, s) in banks.iter().enumerate() {
        let (cx, cz) = ((s.p.x + halo).round() as i64, (s.p.y + halo).round() as i64);
        for z in (cz - reach).max(0)..=(cz + reach).min(side as i64 - 1) {
            for x in (cx - reach).max(0)..=(cx + reach).min(side as i64 - 1) {
                let at = Vec2::new(x as f32 - halo, z as f32 - halo);
                let d = (at - s.p).length_squared();
                let i = z as usize * side + x as usize;
                let own = heights.vertex(x as usize, z as usize);
                let part = own >= s.low - BANK_PART && own <= s.high + BANK_PART;
                if part && d < nearest[i].0 && d <= BANK_REACH * BANK_REACH {
                    nearest[i] = (d, k);
                }
            }
        }
    }
    let mut moved = vec![0.0f32; side * side];
    let mut any = false;
    for (i, &(_, k)) in nearest.iter().enumerate() {
        let Some(s) = banks.get(k) else { continue };
        let (vx, vz) = (i % side, i / side);
        if cells.by_sloped(vx, vz) || cells.by(vx, vz, |k| k == BlockKind::Void) {
            continue;
        }
        let own = heights.vertex(vx, vz);
        let at = Vec2::new(vx as f32 - halo, vz as f32 - halo);
        // How far down the step from the curve (negative on its high side).
        let down = (at - s.p).dot(s.down);
        // Ground on the wrong side of the curve further than the cells ever put it (the
        // metre and a half of D191's vertex rule) stands there for another reason (a
        // sculpted bar): it keeps its height.
        if (down > BANK_LINEAR && own > s.anchor) || (down < -BANK_LINEAR && own < s.anchor) {
            continue;
        }
        // The bank between the two heights, through the anchor on the curve; a vertex
        // already lower than the bank on the high side or higher on the low side keeps to
        // its own side of it, so the bank meets the ground round it without a step.
        let (low, high) = if own > s.anchor {
            (s.low, own)
        } else {
            (own, s.high)
        };
        let k = BANK_SLOPE
            .min((s.high - s.anchor) / BANK_LINEAR)
            .min((s.anchor - s.low) / BANK_LINEAR);
        let profile = if down <= BANK_LINEAR {
            s.anchor - k * down
        } else {
            s.anchor - k * BANK_LINEAR - BANK_SLOPE * (down - BANK_LINEAR)
        };
        let h = profile.clamp(low.min(high), high.max(low));
        if (h - own).abs() > 0.005 {
            moved[i] = h - own;
            any = true;
        }
    }
    any.then_some(moved)
}

/// The painted ground (`terrain/paint.grid`, D188) as one weight layer per painted biome
/// layer, by its albedo: `f32` weights 0–1 per paint sample ([`paint::side`]²). The map
/// preview and the grass read these; the terrain reads the weights themselves.
fn painted_layers(terrain: &TerrainData, biome: &BiomeConfig) -> Vec<PaintLayer> {
    let Some(paint) = terrain
        .weights
        .as_ref()
        .and_then(|g| paint::Paint::decode(g, terrain.size).ok())
    else {
        return Vec::new();
    };
    let layers = biome.terrain.ordered();
    let mut out = Vec::new();
    for (k, weights) in paint.layers.iter().enumerate() {
        let Some(layer) = layers.get(k + 1) else {
            continue;
        };
        if weights.iter().all(|&w| w == 0) {
            continue;
        }
        out.push(PaintLayer {
            material: layer.albedo.clone(),
            weights: floats(weights.iter().map(|&w| f32::from(w) / 255.0)),
            variants: None,
        });
    }
    out
}

struct MeshBuilder {
    vertices: Vec<CliffVertex>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    /// A grid of `rows` × `cols` points (row-major) as triangles, normals from neighbours.
    fn grid(&mut self, points: &[Vec3], rows: usize, cols: usize) {
        let base = self.vertices.len() as u32;
        for r in 0..rows {
            for c in 0..cols {
                let p = |rr: usize, cc: usize| points[rr.min(rows - 1) * cols + cc.min(cols - 1)];
                let du = p(r, c + 1) - p(r, c.saturating_sub(1));
                let dv = p(r + 1, c) - p(r.saturating_sub(1), c);
                let n = dv.cross(du).normalize_or(Vec3::Y);
                self.vertices.push(CliffVertex {
                    position: points[r * cols + c].to_array(),
                    normal: n.to_array(),
                    occlusion: 1.0,
                    wall: [0.0, 1.0],
                });
            }
        }
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                let i = base + (r * cols + c) as u32;
                let j = i + cols as u32;
                self.indices
                    .extend_from_slice(&[i, j, i + 1, i + 1, j, j + 1]);
            }
        }
    }
}

/// One steep crossing of a level's middle height: a segment of contour, its two ends'
/// tops and bottoms and the way down.
#[derive(Clone)]
struct Segment {
    a: Vec2,
    b: Vec2,
    top: [f32; 2],
    bottom: [f32; 2],
    down: Vec2,
    /// From each end to the wall's face and to the back of its top: on the cells' edge
    /// (the low corners of the crossed cell edges) and [`BACK`] behind it, mitred with the
    /// segment joined there so neighbouring walls meet in a corner.
    faces: [Vec2; 2],
    backs: [Vec2; 2],
    /// From each end to where the top's front stops when kit pieces stand there: [`LIP`]
    /// behind the face, so the pieces' lips show.
    fronts: [Vec2; 2],
    /// The vertex cell (x, z, in the terrain's grid) the segment crosses, and the drop
    /// that made it a wall there.
    cell: (usize, usize),
    step: f32,
    /// A wall ending against a higher one in its cell (a T): its end there is no open
    /// end.
    stem: bool,
    /// Part of a tail ([`tails`]): no drop of the levels made it, so nothing sinks behind
    /// it and no clean wall or top is drawn for it.
    tail: bool,
}

impl Segment {
    /// How far the cells' edge lies ahead of the segment, along its way down: half a
    /// cell along an axis, half a cell's diagonal along a diagonal.
    fn edge(&self) -> f32 {
        0.5 * self.down.x.abs().max(self.down.y.abs())
    }

    /// The face's and the top's back edge's points `u` of the way from `a` to `b`.
    fn face_at(&self, u: f32) -> Vec2 {
        let at = self.a + (self.b - self.a) * u;
        at + self.faces[0] + (self.faces[1] - self.faces[0]) * u
    }

    fn back_at(&self, u: f32) -> Vec2 {
        let at = self.a + (self.b - self.a) * u;
        at + self.backs[0] + (self.backs[1] - self.backs[0]) * u
    }

    fn front_at(&self, u: f32) -> Vec2 {
        let at = self.a + (self.b - self.a) * u;
        at + self.fronts[0] + (self.fronts[1] - self.fronts[0]) * u
    }
}

/// How far behind the cells' edge a wall's top reaches: over the steep cell, the one
/// behind it (the drop moves there, [`behind_walls`]) and the next, whose ground is still
/// lit as leaning towards the drop, and a little more along a diagonal.
const BACK: f32 = 3.4;

/// Where kit pieces stand, how far behind the cells' edge a wall's top stops: past where
/// their lips round over and bite back (the piece contract, `RockLook::lip_bite`), over
/// their flat tops, so the lips' broken outline shows.
const LIP: f32 = 1.3;

/// How far a lower wall's end runs in past the line of the higher wall it meets (a T), so
/// its rock ends inside the higher one's.
const STEM_PAST: f32 = 0.25;

/// Where the lines `p · n1 = o1` and `p · n2 = o2` meet: the corner of two walls' offset
/// lines; along one line when they run (nearly) parallel.
fn corner(n1: Vec2, o1: f32, n2: Vec2, o2: f32) -> Vec2 {
    let det = n1.x * n2.y - n1.y * n2.x;
    if det.abs() < 0.2 {
        return n1 * o1;
    }
    let p = Vec2::new(o1 * n2.y - o2 * n1.y, n1.x * o2 - n2.x * o1) / det;
    p.clamp_length_max(o1.abs().max(o2.abs()) * 2.5)
}

/// Each end's face and top offsets, mitred with the segment joined there.
fn mitre(segments: &mut [Segment]) {
    use std::collections::BTreeMap;
    let key = |p: Vec2| ((p.x * 64.0).round() as i64, (p.y * 64.0).round() as i64);
    let mut at: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, s) in segments.iter().enumerate() {
        at.entry(key(s.a)).or_default().push(i);
        at.entry(key(s.b)).or_default().push(i);
    }
    for i in 0..segments.len() {
        let ends = [segments[i].a, segments[i].b];
        let (own, edge) = (segments[i].down, segments[i].edge());
        for (e, p) in ends.into_iter().enumerate() {
            let others = at.get(&key(p)).map_or(&[][..], |v| v.as_slice());
            // The wall joined here: the other one at this end (a wall turning back on
            // itself, a ramp's side leaving a cliff, keeps its own line).
            let joined = others
                .iter()
                .copied()
                .find(|&j| j != i && segments[j].down.dot(own) > -0.1);
            let (face, back, front) = match joined {
                Some(j) => {
                    let (n, o) = (segments[j].down, segments[j].edge());
                    (
                        corner(own, edge, n, o),
                        corner(own, edge - BACK, n, o - BACK),
                        corner(own, edge - LIP, n, o - LIP),
                    )
                }
                None => (own * edge, own * (edge - BACK), own * (edge - LIP)),
            };
            segments[i].faces[e] = face;
            segments[i].backs[e] = back;
            segments[i].fronts[e] = front;
        }
    }
}

/// The walls along every steep drop of `base` (the ground before its sculpted shape, so a
/// sculpted slope never becomes a wall), standing on `heights` (the surface). `rocky` says
/// whether the wall at a place (world x, z) is a rock kit's (D193).
fn contours(
    heights: &Heights,
    base: &Heights,
    cells: &Cells,
    side: usize,
    rocky: &dyn Fn(Vec2) -> bool,
) -> Vec<Segment> {
    // The least drop that makes a wall ([`WALL_STEP`]); beside a ramp less, so its sides
    // keep their walls almost to its foot; on a hill a little less, so the cliff it leans
    // on stands on into it.
    let ramp = |vx: usize, vz: usize| cells.by_sloped(vx, vz);
    let halo = MAP_HALO as f32;
    let mut out = Vec::new();
    for z in 0..side - 1 {
        for x in 0..side - 1 {
            // A slope is a hill, not a wall (D128): on its cells a wall stands only where
            // the cliff it leans on stands on above it (its flanks are gentler, D158).
            let on_slope = cells.slope(x, z);
            let h = [
                base.vertex(x, z),
                base.vertex(x + 1, z),
                base.vertex(x + 1, z + 1),
                base.vertex(x, z + 1),
            ];
            let (lo, hi) = (
                h.iter().copied().fold(f32::MAX, f32::min),
                h.iter().copied().fold(f32::MIN, f32::max),
            );
            // How far the sculpted shape lifts each corner (D122): the wall's top and foot
            // at each end follow it, so a lip falling along a slope runs smooth.
            let lift = [
                heights.vertex(x, z) - h[0],
                heights.vertex(x + 1, z) - h[1],
                heights.vertex(x + 1, z + 1) - h[2],
                heights.vertex(x, z + 1) - h[3],
            ];
            // Each end's top and foot are its own edge's: a ramp's side falls with the
            // ramp instead of stepping down cell by cell.
            let ends = |e: usize| {
                let (i, j) = (e, (e + 1) % 4);
                let (high, low) = if h[i] >= h[j] { (i, j) } else { (j, i) };
                (h[high] + lift[high], h[low] + lift[low])
            };
            let near_ramp = ramp(x, z) || ramp(x + 1, z) || ramp(x + 1, z + 1) || ramp(x, z + 1);
            let step = if on_slope {
                SLOPE_STEP
            } else if near_ramp {
                RAMP_STEP
            } else {
                WALL_STEP
            };
            if !steep(hi - lo, step) {
                continue;
            }
            let corners = [
                Vec2::new(x as f32, z as f32),
                Vec2::new(x as f32 + 1.0, z as f32),
                Vec2::new(x as f32 + 1.0, z as f32 + 1.0),
                Vec2::new(x as f32, z as f32 + 1.0),
            ];
            // A wall crosses each steep edge of the cell at its middle height, so the
            // cells either side of the edge agree where; a ramp's side, falling with the
            // ramp, keeps its wall down to where the drop gives out.
            let crossed: Vec<usize> = (0..4)
                .filter(|&e| steep((h[e] - h[(e + 1) % 4]).abs(), step))
                .collect();
            let at = |e: usize| ((corners[e] + corners[(e + 1) % 4]) * 0.5, ends(e));
            // Each wall a pair of crossings. Where three heights meet in one cell (a cliff
            // above both ground and water), the wall from the highest runs on through it
            // and the lower one's wall ends against it, a T, so neither breaks off. Where
            // a ramp's side crosses the cliff's line a wall's height under the plateau (a
            // ramp standing half before a cliff, D160), the walls down to the lowest ground
            // run on instead: the cliff turns into the ramp's side as it does beside a
            // glued ramp, and the wall above the ramp, its notch's, ends against them. A
            // rock kit's walls keep the first rule there too (D193): its rocks and slabs
            // follow the wall's top, which goes on level along the notch and would step
            // down a wall's height onto the ramp's side.
            let stemmed = crossed.len() == 3;
            // The stem's way down, known from its own edge (the high wall beside it
            // would mislead any sample of the ground).
            let mut stem_down = Vec2::ZERO;
            let pairs: Vec<[(Vec2, (f32, f32)); 2]> = match crossed.len() {
                2 | 4 => crossed
                    .chunks_exact(2)
                    .map(|p| [at(p[0]), at(p[1])])
                    .collect(),
                3 => {
                    // A ramp's side crossing the cliff's line: the cell half the ramp's
                    // (two corners between the highest and the lowest, both a ramp's), the
                    // rest the plateau's and the lower ground's, the plateau a wall
                    // ([`WALL_STEP`]) over the ramp. A ramp's top or foot touching a cliff
                    // (one corner of it), or a ramp reaching to the plateau's lip, keeps
                    // the rule.
                    let vertex = [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)];
                    let middle: Vec<usize> = (0..4)
                        .filter(|&c| h[c] > lo + 0.05 && h[c] < hi - 0.05)
                        .collect();
                    let over_ramp = middle.len() == 2
                        && middle
                            .iter()
                            .all(|&c| cells.by_ramp(vertex[c].0, vertex[c].1));
                    // The wall standing on the highest ground beside it: over the ramp.
                    let above = (0..3)
                        .max_by(|&i, &j| ends(crossed[i]).1.total_cmp(&ends(crossed[j]).1))
                        .unwrap_or(0);
                    let (top, foot) = ends(crossed[above]);
                    let highest = (0..4).max_by(|&i, &j| h[i].total_cmp(&h[j])).unwrap_or(0);
                    let centre = (corners[0] + corners[2]) * 0.5;
                    let plateau = corners[highest] * 2.0 - centre - Vec2::splat(halo);
                    let stem = if over_ramp && steep(top - foot, WALL_STEP) && !rocky(plateau) {
                        above
                    } else {
                        (0..3)
                            .min_by(|&i, &j| ends(crossed[i]).0.total_cmp(&ends(crossed[j]).0))
                            .unwrap_or(0)
                    };
                    let main: Vec<usize> =
                        (0..3).filter(|&i| i != stem).map(|i| crossed[i]).collect();
                    let e = crossed[stem];
                    let (from, level) = at(e);
                    let (i, j) = (e, (e + 1) % 4);
                    let (high, low) = if h[i] >= h[j] { (i, j) } else { (j, i) };
                    stem_down = corners[low] - corners[high];
                    // Straight in from its edge to the high wall's line and a little past
                    // it, so the lower wall's rock and top run into the higher one's.
                    let centre = (corners[0] + corners[2]) * 0.5;
                    let reach = if (main[0] + 2) % 4 == main[1] {
                        0.5
                    } else {
                        1.0
                    };
                    let joint = from + (centre - from) * 2.0 * (reach + STEM_PAST);
                    vec![[at(main[0]), at(main[1])], [(from, level), (joint, level)]]
                }
                _ => Vec::new(),
            };
            for (pair, [(pa, la), (pb, lb)]) in pairs.into_iter().enumerate() {
                let (mut a, mut b) = (pa - Vec2::splat(halo), pb - Vec2::splat(halo));
                let (mut ta, mut tb) = (la, lb);
                let stem = stemmed && pair == 1;
                // The way down: across the segment, to whichever side is lower (a cell's
                // own slope says nothing where two walls cross it).
                let across = Vec2::new(-(b - a).y, (b - a).x).normalize_or(Vec2::X);
                let mid = (a + b) * 0.5;
                let side = |d: Vec2| {
                    let p = mid + d * 0.3;
                    heights.at(p.x, p.y)
                };
                let down = if stem {
                    stem_down
                } else if side(across) <= side(-across) {
                    across
                } else {
                    -across
                };
                // Wound so the wall's front (dv × du) faces down the slope.
                let dir = b - a;
                if -dir.y * down.x + dir.x * down.y < 0.0 {
                    std::mem::swap(&mut a, &mut b);
                    std::mem::swap(&mut ta, &mut tb);
                }
                out.push(Segment {
                    a,
                    b,
                    top: [ta.0, tb.0],
                    bottom: [ta.1, tb.1],
                    down,
                    faces: [down * 0.5; 2],
                    backs: [down * (0.5 - BACK); 2],
                    fronts: [down * (0.5 - LIP); 2],
                    cell: (x, z),
                    step,
                    stem,
                    tail: false,
                });
            }
        }
    }
    out
}

/// How far under the ground a tail's top has sunk where its drop is gone, so its last
/// piece dives into the ground instead of ending in a step.
const TAIL_SINK: f32 = 0.45;
/// The longest tail, metres.
const TAIL_REACH: usize = 12;
/// How much less a tail's drop is at each further metre for it to go on.
const TAIL_SHRINK: f32 = 0.02;

/// Tails: where a kit wall (`kit` per segment) ends because its drop gives out (a ramp's
/// side at its foot, a cliff meeting a slope, D128), it runs on along its line while the
/// ground still drops across it, so its pieces sink into the rising ground and the cliff
/// dies into the hill instead of ending in a cut. A tail's segments follow the surface
/// (`heights`), their tops sinking under it as the drop goes, and keep the drop of the
/// wall they end, so its pieces go on as they were and sink whole, never squashed into
/// slivers or restacked into stubs; they stop where the ground falls away faster than
/// [`TAIL_FALL`]. They sink nothing behind them and take their wall's look (`looks`).
fn tails(segments: &mut Vec<Segment>, looks: &mut Vec<usize>, kit: &[bool], heights: &Heights) {
    use std::collections::BTreeMap;
    let key = |p: Vec2| ((p.x * 64.0).round() as i64, (p.y * 64.0).round() as i64);
    let mut touching: BTreeMap<(i64, i64), u32> = BTreeMap::new();
    for s in segments.iter() {
        *touching.entry(key(s.a)).or_default() += 1;
        *touching.entry(key(s.b)).or_default() += 1;
    }
    for i in 0..kit.len() {
        if !kit[i] || segments[i].stem {
            continue;
        }
        let s = segments[i].clone();
        let dir = (s.b - s.a).normalize_or_zero();
        if dir == Vec2::ZERO {
            continue;
        }
        let offset = s.down * s.edge();
        for (e, way) in [(1usize, dir), (0, -dir)] {
            let end = if e == 1 { s.b } else { s.a };
            if touching.get(&key(end)).copied().unwrap_or(0) != 1 {
                continue;
            }
            // Where the tail has come to: the point, its top and foot, and the ground's
            // own drop there.
            let open = s.top[e] - s.bottom[e];
            // The point, its top, the ground's own drop there.
            let mut from = (end, s.top[e], open);
            for step in 0..TAIL_REACH {
                let to = from.0 + way;
                let (high, low) = (to - s.down * 0.5, to + s.down * 0.5);
                let ground = heights.at(high.x, high.y);
                let bottom = heights.at(low.x, low.y).min(ground);
                let drop = ground - bottom;
                // Only where the drop gives out: it shrinks at once, and on. A drop that
                // stays is ground sloping across the line (a ramp's own fall, a hill's), not a
                // wall dying into it: the tail stops there, never crossing a ramp's head.
                let shrinks = if step == 0 {
                    drop < from.2 - 0.1
                } else {
                    drop < from.2 - TAIL_SHRINK
                };
                let sunk = TAIL_SINK * (1.0 - drop / open.max(0.1)).clamp(0.0, 1.0);
                let next = (to, ground - sunk, drop);
                if from.2 < TAIL_END || !shrinks || from.1 - next.1 > TAIL_FALL {
                    break;
                }
                let ends = if e == 1 { [from, next] } else { [next, from] };
                segments.push(Segment {
                    a: ends[0].0,
                    b: ends[1].0,
                    top: [ends[0].1, ends[1].1],
                    bottom: [ends[0].1 - open, ends[1].1 - open],
                    down: s.down,
                    faces: [offset; 2],
                    backs: [offset - s.down * BACK; 2],
                    fronts: [offset - s.down * LIP; 2],
                    cell: s.cell,
                    step: s.step,
                    stem: false,
                    tail: true,
                });
                looks.push(looks[i]);
                if touching.contains_key(&key(to)) {
                    break;
                }
                from = next;
            }
        }
    }
}

/// Where a wall takes its look from: this far behind the cells' edge, in the cell at the
/// wall's top (which the steep cell is).
const CAP_SAMPLE: f32 = 0.5;

/// Where a clean wall's top reads its ground's paint at its front: this far behind the
/// cells' edge, past the cell the wall crosses (along a diagonal too), where only the
/// plateau's own vertices weigh in and none of the ground at the wall's foot.
const CAP_PAINT: f32 = 1.1;

/// How far a wall's top floats over the plateau's ground: just clear of it, with no step
/// a contact shadow would outline.
const LIFT: f32 = 0.01;

/// One stretch of wall (D125, as StarCraft's cliffs): its face straight down from the
/// plateau's height past its foot, lit a little darker towards the foot, and its top: a
/// flat strip of the plateau's ground reaching back over the drop's steep cell. Where
/// kit pieces stand (`mesh` none) only the top, stopping short of their lips.
fn wall(mesh: Option<&mut MeshBuilder>, caps: &mut WallCaps, s: &Segment) {
    let length = (s.b - s.a).length();
    let cols = ((length / 0.33).ceil() as usize).max(1) + 1;
    let drop = (s.top[0] - s.bottom[0]).max(0.5);
    let rows = ((drop / 0.33).ceil() as usize).max(2) + 1;
    let mut points = Vec::with_capacity(rows * cols);
    let mut bands = Vec::with_capacity(rows * cols);
    let first = caps.vertices.len() as u32;
    // Where the face turns on one point (a corner between a level wall and a ramp's side,
    // whose tops differ there), the top's front keeps one height, the lower: two heights at
    // one point would stand the top up in a sliver.
    let turns = (s.face_at(1.0) - s.face_at(0.0)).length() < 0.05;
    for r in 0..rows {
        for c in 0..cols {
            let u = c as f32 / (cols - 1) as f32;
            let face = s.face_at(u);
            let bottom = s.bottom[0] + (s.bottom[1] - s.bottom[0]) * u;
            let top = s.top[0] + (s.top[1] - s.top[0]) * u;
            let front_top = if turns { s.top[0].min(s.top[1]) } else { top };
            let f = r as f32 / (rows - 1) as f32;
            let y = top + LIFT + (bottom - 0.3 - top - LIFT) * f;
            points.push(Vec3::new(face.x, y, face.y));
            bands.push([(top + LIFT - y) / (top - bottom).max(0.5), drop]);
            if r == 0 {
                let inward = s.down.normalize_or_zero() * CAP_PAINT;
                let back = s.back_at(u);
                // A clean wall's top runs to the face and reads its ground behind the
                // cell it crosses; one stopping short of kit pieces reads where it lies, as their own
                // tops do, so the ground's paint runs on across its front edge.
                let (front, sample) = if mesh.is_some() {
                    (face, face - inward)
                } else {
                    (s.front_at(u), s.front_at(u))
                };
                for (p, sample, y) in [(back, back, top), (front, sample, front_top)] {
                    caps.vertices.push(CapVertex {
                        position: [p.x, y + LIFT, p.y],
                        sample: sample.to_array(),
                    });
                }
            }
        }
    }
    for c in 0..cols as u32 - 1 {
        let (i, j) = (first + 2 * c, first + 2 * c + 2);
        caps.indices
            .extend_from_slice(&[i, j, i + 1, i + 1, j, j + 1]);
    }
    let Some(mesh) = mesh else {
        return;
    };
    let base = mesh.vertices.len();
    mesh.grid(&points, rows, cols);
    for (k, (v, band)) in mesh.vertices[base..].iter_mut().zip(bands).enumerate() {
        let f = (k / cols) as f32 / (rows - 1) as f32;
        v.occlusion = 1.0 - 0.25 * f;
        v.wall = band;
    }
}

/// The walls, one mesh per wall texture (the biome's, and those a map paints cell by cell
/// at the walls' tops), and their tops.
fn cliffs(
    heights: &Heights,
    base: &Heights,
    cells: &Cells,
    painted: Option<&Grid>,
    recipe: &BlockLook,
) -> Walls {
    let _span = tracing::info_span!("blocks_cliffs").entered();
    let mut caps = WallCaps::default();
    let span = heights.side - 1;
    let mut rock = vec![f32::NEG_INFINITY; span * span];
    let Some(own) = recipe.cliff.as_ref() else {
        return (
            Vec::new(),
            caps,
            Vec::new(),
            None,
            Vec::new(),
            rock,
            Vec::new(),
        );
    };
    let mut lips = Vec::new();
    let looks: Vec<&CliffLook> = std::iter::once(own).chain(&recipe.walls).collect();
    let mut meshes: Vec<MeshBuilder> = looks
        .iter()
        .map(|_| MeshBuilder {
            vertices: Vec::new(),
            indices: Vec::new(),
        })
        .collect();
    let painted = painted.filter(|g| g.0.len() == cells.span * cells.span);
    // The wall a segment takes: the one painted on the cell at its top.
    let look_of = |s: &Segment| {
        let mid = s.face_at(0.5) - s.down.normalize_or_zero() * CAP_SAMPLE;
        let value = painted
            .zip(cells.at(mid.x, mid.y))
            .map_or(0, |(g, i)| g.0[i] as usize);
        if value < looks.len() { value } else { 0 }
    };
    // The kit each look's wall has.
    let kit_looks: Vec<Option<&canopy_render::environment::KitLook>> =
        std::iter::once(recipe.kit.as_ref())
            .chain(recipe.walls.iter().map(|w| w.kit.as_ref()))
            .collect();
    let rocky_at = |p: Vec2| {
        let value = painted
            .zip(cells.at(p.x, p.y))
            .map_or(0, |(g, i)| g.0[i] as usize);
        kit_looks[if value < looks.len() { value } else { 0 }].is_some_and(|k| k.rocks.is_some())
    };
    let mut segments = contours(heights, base, cells, heights.side, &rocky_at);
    mitre(&mut segments);
    // Walls falling into a void end a little past where the abyss has swallowed them.
    let into_void = |s: &Segment| {
        [s.a, (s.a + s.b) * 0.5, s.b].iter().any(|&p| {
            [0.6, 1.5].iter().any(|&d| {
                let below = p + s.down * d;
                cells
                    .at(below.x, below.y)
                    .is_some_and(|i| cells.kind[i] == BlockKind::Void)
            })
        })
    };
    // The kit each segment's wall has, where it can stand (not falling into a void).
    let mut kits = Vec::new();
    let mut kit_index = vec![None; kit_looks.len()];
    for (look, k) in kit_looks.iter().enumerate() {
        if let Some(k) = k {
            kit_index[look] = Some(kits.len());
            kits.push(*k);
        }
    }
    let mut looks_of: Vec<usize> = segments.iter().map(&look_of).collect();
    // The kit walls run on where their drop gives out, and round their 45° turns.
    let stands: Vec<bool> = segments
        .iter()
        .zip(&looks_of)
        .map(|(s, &look)| kit_index[look].is_some() && !into_void(s))
        .collect();
    if !kits.is_empty() {
        tails(&mut segments, &mut looks_of, &stands, heights);
    }
    let kit_of: Vec<Option<usize>> = segments
        .iter()
        .zip(&looks_of)
        .enumerate()
        .map(|(i, (s, &look))| kit_index[look].filter(|_| s.tail || stands[i]))
        .collect();
    kit::round(&mut segments, &kit_of);
    // The segments a rock kit stands on (D193): a plain wall's sheet and top, no lip.
    let rocky: Vec<bool> = kit_of
        .iter()
        .map(|k| k.is_some_and(|k| kits[k].rocks.is_some()))
        .collect();
    let placed = (!kits.is_empty()).then(|| {
        kit::place(&kit::Input {
            segments: &segments,
            kit_of,
            kits,
            ground: Some(heights),
            stretches: &cells.stretches,
            curves: &cells.curves,
        })
    });
    for (i, s) in segments.iter().enumerate() {
        if (s.b - s.a).length() < 0.05 {
            continue;
        }
        // A rock kit's wall (D193) stands straight down from its top edge, the plain wall's
        // sheet with the ground's top out to it, its rocks laid over the sheet.
        if rocky[i] && placed.as_ref().is_some_and(|p| p.covered[i]) {
            mark_rock(&mut rock, span, s);
            if !s.tail {
                // The sheet only: its top is the ground's own, cell by cell (`ground_tops`).
                wall(Some(&mut meshes[looks_of[i]]), &mut WallCaps::default(), s);
            }
            continue;
        }
        if let Some(placed) = placed.as_ref().filter(|p| p.covered[i]) {
            // The top stops short of the plates of the pieces at each end (a metre
            // before their inner end), or just behind the lips of pieces with none
            // (corners), so it meets the rock there with no gap.
            let reach = placed.plates[i].map(|p| (p - 1.0).max(LIP));
            lips.push(Lip {
                a: s.face_at(0.0),
                b: s.face_at(1.0),
                down: s.down.normalize_or_zero(),
                reach: reach[0].max(reach[1]),
                tail: s.tail,
            });
            mark_rock(&mut rock, span, s);
            if s.tail {
                continue;
            }
            let cut = Segment {
                fronts: [0, 1].map(|e| s.faces[e] + (s.fronts[e] - s.faces[e]) * (reach[e] / LIP)),
                ..s.clone()
            };
            wall(None, &mut caps, &cut);
            continue;
        }
        if s.tail {
            continue;
        }
        // No kit stands here: the plain wall is its rock.
        mark_rock(&mut rock, span, s);
        let mesh = &mut meshes[looks_of[i]];
        if into_void(s) {
            let reach = recipe.abyss.fade + 1.0;
            let shallow = Segment {
                bottom: [
                    s.bottom[0].max(s.top[0] - reach),
                    s.bottom[1].max(s.top[1] - reach),
                ],
                ..s.clone()
            };
            wall(Some(mesh), &mut caps, &shallow);
        } else {
            wall(Some(mesh), &mut caps, s);
        }
    }
    let meshes = meshes
        .into_iter()
        .zip(looks)
        .filter(|(mesh, _)| !mesh.indices.is_empty())
        .map(|(mesh, look)| CliffMesh {
            vertices: mesh.vertices,
            indices: mesh.indices,
            albedo: look.albedo.clone(),
            normal: look.normal.clone(),
            tile: look.tile,
            roughness: look.roughness,
        })
        .collect();
    let (steep, rocky): (Vec<SteepCell>, Vec<bool>) = segments
        .iter()
        .zip(&rocky)
        .filter(|(s, _)| !s.tail)
        .map(|(s, &r)| ((s.cell, s.step), r))
        .unzip();
    let rocks = placed.map(|p| p.layout).filter(|l| !l.kits.is_empty());
    (meshes, caps, steep, rocks, lips, rock, rocky)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rock kit's walls (D193) sink the ground behind them and give it back as their tops,
    /// cell by cell: on a plateau with a diagonal corner, a bay four cells wide and a ramp
    /// down its side, every cell whose ground sank or a wall falls through has its top, so
    /// no dent shows where the lip slabs are not drawn; and no top stands as a wall.
    #[test]
    fn a_rock_kits_tops_cover_all_the_ground_its_walls_sank() {
        use canopy_content::map::blocks::{Block, Cut};
        use canopy_content::map::ramp::{Edges, Fall, Ramp};
        let rock = |model: &str, top: f32| serde_json::json!({"model": model, "min": [-0.5, 0.0, -0.5], "max": [0.5, top, 0.5]});
        let recipe: BlockLook = serde_json::from_value(serde_json::json!({
            "cliff": {"albedo": "a", "tile": 4, "roughness": 0.8},
            "kit": {"rocks": {"face": [rock("face", 1.0)], "lip": [rock("lip", 0.2)], "rubble": [rock("rubble", 0.5)]},
                    "rock": {"albedo": "r", "band": 6, "tile": 6, "roughness": 0.8}}
        }))
        .unwrap();
        let mut blocks = Blocks::flat(128);
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 0..side {
                blocks.set(x, z, Block::ground(2));
            }
        }
        for z in 40..=83 {
            for x in 40..=83 {
                blocks.set(x, z, Block::ground(3));
            }
        }
        // A diagonal corner four cells across, a bay four cells wide, and a ramp down the
        // south side.
        for j in 0..4 {
            for i in 0..4 {
                let block = match (i + j).cmp(&3) {
                    std::cmp::Ordering::Less => continue,
                    std::cmp::Ordering::Equal => Block {
                        cut: Cut::SouthEast,
                        ..Block::ground(3)
                    },
                    std::cmp::Ordering::Greater => Block::ground(2),
                };
                blocks.set(80 + i, 80 + j, block);
            }
        }
        for z in 40..44 {
            for x in 60..64 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        blocks.ramps.push(Ramp {
            x: 56 - MAP_HALO as i32,
            z: 84 - MAP_HALO as i32,
            fall: Fall::S,
            width: 8,
            length: 8,
            cut: 0,
            edges: Edges::Straight,
        });
        let mut terrain = blocks.terrain(128);
        let vertices = terrain.vertices() as usize;
        let span = vertices - 1;
        let cells = classify(&blocks, terrain.span() as usize);
        ground(&mut terrain, &cells);
        let read = |grid: &Grid| -> Vec<f32> {
            grid.0
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect()
        };
        let stood = read(&terrain.heights);
        let shaped = shape(&mut terrain, &blocks, &cells, &recipe, None);
        let now = read(&terrain.heights);
        let halo = MAP_HALO as f32;
        let mut topped = vec![false; span * span];
        for t in shaped.caps.indices.chunks(3) {
            let p = [t[0], t[1], t[2]].map(|i| shaped.caps.vertices[i as usize].position);
            let centre = [
                (p[0][0] + p[1][0] + p[2][0]) / 3.0 + halo,
                (p[0][2] + p[1][2] + p[2][2]) / 3.0 + halo,
            ];
            topped[centre[1].floor() as usize * span + centre[0].floor() as usize] = true;
            // Never upright: a top lies as the ground did.
            let normal = (Vec3::from(p[1]) - Vec3::from(p[0]))
                .cross(Vec3::from(p[2]) - Vec3::from(p[0]))
                .normalize_or_zero();
            assert!(normal.y.abs() > 0.5, "a top stands upright at {centre:?}");
        }
        let mut sunk = 0;
        for z in 0..span {
            for x in 0..span {
                let corners = [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)]
                    .map(|(vx, vz)| vz * vertices + vx);
                if corners.iter().any(|&i| stood[i] - now[i] > 0.01) {
                    sunk += 1;
                    assert!(
                        topped[z * span + x],
                        "sunk ground with no top at ({x}, {z})"
                    );
                }
            }
        }
        assert!(sunk > 100, "the walls sank the ground behind them: {sunk}");
    }

    /// One decision for every wall (D159): on a plateau with a hill cut into its edge (the
    /// hill's two ends), a ramp down its side and a shore of deep and shallow water at its
    /// foot, laid with a cliff kit, no triangle of the drawn ground stands sheer with no
    /// rock before it; the ground behind the rock drops as before.
    #[test]
    fn no_ground_stands_sheer_with_no_rock_before_it() {
        use canopy_content::map::blocks::Block;
        let mut blocks = kit::tests::coarse();
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 0..side {
                blocks.set(x, z, Block::ground(if x >= 20 { 3 } else { 1 }));
            }
        }
        // The hill: the low ground rises into the plateau, reaching in past its edge.
        for z in 6..12 {
            for x in 16..24 {
                blocks.set(
                    x,
                    z,
                    Block {
                        kind: BlockKind::Slope,
                        ..Block::ground(1)
                    },
                );
            }
        }
        // A ramp down from a ledge at level 2 beside the plateau.
        for z in 18..24 {
            for x in 14..20 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        for x in [12, 13] {
            blocks.set(
                x,
                21,
                Block {
                    kind: BlockKind::Ramp,
                    ..Block::ground(2)
                },
            );
        }
        // A lake at the plateau's foot, deep beside the cliff, shallow beyond.
        for z in 28..36 {
            for x in 8..20 {
                let kind = if x >= 14 {
                    BlockKind::Deep
                } else {
                    BlockKind::Shallow
                };
                blocks.set(
                    x,
                    z,
                    Block {
                        kind,
                        ..Block::ground(1)
                    },
                );
            }
        }
        // Over the lake the plateau rises inland from its edge (sculpted, D122, as a tilted
        // mesa), its lip kept at its level by the water: the ground behind the rock stands
        // higher than the wall's top.
        let mut blocks = blocks.refined(4);
        let n = blocks.corners();
        blocks.shape = Some(
            (0..n * n)
                .map(|k| {
                    let (i, j) = ((k % n) as i32, (k / n) as i32);
                    if (112..=144).contains(&j) && i >= 80 {
                        ((i - 80).min(8) * 50) as i16
                    } else {
                        0
                    }
                })
                .collect(),
        );
        assert!(
            canopy_content::map::slope::check(&blocks).is_empty(),
            "{:?}",
            canopy_content::map::slope::check(&blocks)
        );
        let recipe = kit::tests::recipe();
        let mut terrain = blocks.terrain(128);
        let span = terrain.span() as usize;
        let cells = classify(&blocks, span);
        ground(&mut terrain, &cells);
        let before = terrain.heights.clone();
        let shaped = shape(&mut terrain, &blocks, &cells, &recipe, None);
        let vertices = terrain.vertices() as usize;
        assert!(shaped.rocks.is_some(), "the kit stands along the walls");
        let void: Vec<bool> = cells.kind.iter().map(|&k| k == BlockKind::Void).collect();
        let bare = bare_sheer(&terrain.heights, &shaped.rock, &void, vertices);
        assert!(bare.is_empty(), "sheer with no rock before it: {bare:?}");
        assert!(shaped.rock.iter().any(|&t| t > f32::NEG_INFINITY));
        assert_ne!(before, terrain.heights, "the walls' drop moved behind them");
    }

    /// A plateau whose edge curves round in steps of one block (D190: a stair of 1 m cells,
    /// no cuts), laid with a cliff kit: rock stands along it and no triangle of the drawn
    /// ground stands sheer with no rock before it.
    #[test]
    fn a_curved_cliff_of_one_metre_steps_stands_in_rock() {
        use canopy_content::map::blocks::Block;
        let mut blocks = Blocks::flat(128);
        let side = blocks.side as i32;
        // A quarter disc of 70 m round the map's corner, two levels up.
        for z in 0..side {
            for x in 0..side {
                let (dx, dz) = (x - 16, z - 16);
                if dx * dx + dz * dz < 70 * 70 {
                    blocks.set(x, z, Block::ground(3));
                }
            }
        }
        let recipe = kit::tests::recipe();
        let mut terrain = blocks.terrain(128);
        let span = terrain.span() as usize;
        let cells = classify(&blocks, span);
        ground(&mut terrain, &cells);
        let shaped = shape(&mut terrain, &blocks, &cells, &recipe, None);
        let vertices = terrain.vertices() as usize;
        let rocks = shaped
            .rocks
            .as_ref()
            .expect("the kit stands along the walls");
        assert!(rocks.kits.iter().map(|k| k.pieces.len()).sum::<usize>() > 20);
        let void: Vec<bool> = cells.kind.iter().map(|&k| k == BlockKind::Void).collect();
        let bare = bare_sheer(&terrain.heights, &shaped.rock, &void, vertices);
        assert!(bare.is_empty(), "sheer with no rock before it: {bare:?}");
    }

    /// Placed ramps (D160) go through the same one decision: glued to a plateau's face,
    /// cut into it, half and half, and a natural one spilling sand, each laid with a cliff
    /// kit, and no triangle of their ground stands sheer with no rock before it.
    #[test]
    fn placed_ramps_leave_no_sheer_ground_without_rock() {
        use canopy_content::map::blocks::Block;
        use canopy_content::map::ramp::{self, Edges, Fall, Ramp};
        let mut blocks = kit::tests::coarse();
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 20..side {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let mut blocks = blocks.refined(4);
        // The plateau's edge at world x 64, every ramp falling west from it.
        let at = |z: i32, width: u8, length: u8, cut: u8, edges: Edges| Ramp {
            x: 64,
            z,
            fall: Fall::W,
            width,
            length,
            cut,
            edges,
        };
        for r in [
            at(18, 12, 12, 0, Edges::Straight),
            at(42, 12, 12, 12, Edges::Straight),
            at(66, 12, 16, 8, Edges::Straight),
            at(96, 8, 16, 4, Edges::Natural),
        ] {
            let fits = ramp::fit(&blocks, &r, &ramp::occupied(&blocks, None));
            assert_eq!(fits, Ok((2, 1)), "{r:?}");
            blocks.ramps.push(r);
        }
        let recipe = kit::tests::recipe();
        let mut terrain = blocks.terrain(128);
        let span = terrain.span() as usize;
        let cells = classify(&blocks, span);
        assert!(cells.kind.contains(&BlockKind::Ramp));
        assert!(
            cells.kind.contains(&BlockKind::Slope),
            "the natural one spills"
        );
        ground(&mut terrain, &cells);
        let shaped = shape(&mut terrain, &blocks, &cells, &recipe, None);
        let vertices = terrain.vertices() as usize;
        assert!(shaped.rocks.is_some(), "the kit stands along the walls");
        let void: Vec<bool> = cells.kind.iter().map(|&k| k == BlockKind::Void).collect();
        let bare = bare_sheer(&terrain.heights, &shaped.rock, &void, vertices);
        assert!(bare.is_empty(), "sheer with no rock before it: {bare:?}");
    }

    /// Ramps on a round plateau's edge (D191): no wall stands across a ramp's top, where
    /// its ground runs back to the curve, and beside a natural one only the cliff on the
    /// curve itself, none in front of it.
    #[test]
    fn ramps_on_a_round_outline_end_its_cliff_where_they_meet_it() {
        use canopy_content::map::curves::{Direction, EdgeRamp};
        use canopy_content::map::outline::{Outline, OutlineKind};
        use canopy_content::map::ramp::Edges;
        let mut blocks = Blocks::flat(128);
        let prior = blocks.clone();
        let points = (0..12)
            .map(|i| {
                let a = i as f32 / 12.0 * std::f32::consts::TAU;
                [50.0 + 20.0 * a.cos(), 50.0 + 20.0 * a.sin()]
            })
            .collect();
        blocks.outlines = vec![Outline {
            id: "p".into(),
            points,
            sharp: Vec::new(),
            level: 2,
            kind: OutlineKind::Ground,
            settings: Default::default(),
        }];
        let ramp = |along: f32, width: u8, edges| EdgeRamp {
            outline: "p".into(),
            along,
            width,
            length: 12,
            cut: 0,
            edges,
            direction: Direction::Out,
        };
        blocks.curves.ramps = vec![ramp(3.0, 10, Edges::Natural), ramp(9.0, 8, Edges::Straight)];
        blocks.settle_outlines(&prior);
        let terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let heights = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let cells = classify(&blocks, terrain.span() as usize);
        let walls: Vec<Vec2> = contours(&heights, &heights, &cells, side, &|_| false)
            .into_iter()
            .map(|s| (s.a + s.b) * 0.5)
            .collect();
        let curve = blocks.outlines[0].curve();
        let off_curve = |w: Vec2| {
            curve
                .iter()
                .map(|c| Vec2::new(c.p[0] as f32, c.p[1] as f32).distance(w))
                .fold(f32::MAX, f32::min)
        };
        for laid in blocks.laid_ramps() {
            let f = laid.frame;
            for &w in &walls {
                let (s, t) = f.st(w.x, w.y);
                assert!(
                    !(t.abs() < f.half - 1.0 && s > -f.cut - 4.0 && s < 1.0),
                    "a wall across the top of {:?} at {w} (s {s}, t {t})",
                    laid.ramp.edges
                );
                if laid.spread > 0.0 && t.abs() < laid.span() && s > -6.0 && s < 2.0 {
                    assert!(
                        off_curve(w) < 1.2,
                        "a wall before the curve beside the natural ramp at {w} (s {s}, t {t})"
                    );
                }
            }
        }
    }

    /// Soft banks (D196): a shallow lake's and a shallow river's drawn ground crosses the
    /// water's surface on their own curves, at any angle, not where the cells end; the
    /// simulation's ground is untouched.
    #[test]
    fn shallow_water_meets_its_banks_on_its_curve() {
        use canopy_content::map::curves::{Lake, River};
        use canopy_content::map::outline::{Outline, OutlineKind};
        let mut blocks = Blocks::flat(128);
        let prior = blocks.clone();
        let level = blocks.terrain(128);
        let ground_at = Heights {
            bytes: &level.heights.0,
            side: level.vertices() as usize,
        }
        .at(10.0, 10.0);
        let surface = ground_at - 0.34;
        let points = (0..14)
            .map(|i| {
                let a = i as f32 / 14.0 * std::f32::consts::TAU;
                let r = 18.0 + 3.0 * (3.0 * a).sin();
                [45.0 + r * a.cos(), 45.0 + 0.8 * r * a.sin()]
            })
            .collect();
        blocks.outlines = vec![Outline {
            id: "lake".into(),
            points,
            sharp: Vec::new(),
            level: 1,
            kind: OutlineKind::Water,
            settings: Default::default(),
        }];
        blocks.curves.lakes = vec![Lake {
            outline: "lake".into(),
            surface,
            depth: 0.8,
        }];
        blocks.curves.rivers = vec![River {
            id: "river".into(),
            points: vec![[90.0, 20.0], [100.0, 45.0], [88.0, 70.0], [104.0, 110.0]],
            sharp: Vec::new(),
            surface: vec![surface],
            width: vec![8.0],
            depth: vec![0.7],
        }];
        blocks.settle_outlines(&prior);
        let mut terrain = blocks.terrain(128);
        let simulated = terrain.heights.clone();
        let cells = classify(&blocks, terrain.span() as usize);
        ground(&mut terrain, &cells);
        let banks = soft_banks(&terrain, &cells, None).expect("the water has soft banks");
        assert_eq!(
            terrain.heights, simulated,
            "the simulation's ground is the cells'"
        );
        let side = terrain.vertices() as usize;
        let drawn: Vec<u8> = terrain
            .heights
            .0
            .chunks_exact(4)
            .zip(&banks)
            .flat_map(|(b, m)| (f32::from_le_bytes([b[0], b[1], b[2], b[3]]) + m).to_le_bytes())
            .collect();
        let drawn = Heights {
            bytes: &drawn,
            side,
        };
        // Along the lake's curve and the river's banks, the drawn ground passes through the
        // surface on the curve: dry a metre out, under water a metre in.
        let lake = blocks.outlines[0].curve();
        let mut shore: Vec<(Vec2, Vec2)> = (0..lake.len())
            .step_by(7)
            .map(|k| {
                let p = |k: usize| Vec2::new(lake[k].p[0] as f32, lake[k].p[1] as f32);
                let n = lake.len();
                let along = (p((k + 1) % n) - p((k + n - 1) % n)).normalize();
                let centre = Vec2::splat(45.0);
                let out = along.perp() * along.perp().dot(p(k) - centre).signum();
                (p(k), out)
            })
            .collect();
        for reach in blocks.curves.rivers[0].course().iter().step_by(9).skip(2) {
            let (p, dir) = (
                Vec2::new(reach.p[0] as f32, reach.p[1] as f32),
                Vec2::new(reach.dir[0] as f32, reach.dir[1] as f32),
            );
            let half = reach.half as f32;
            shore.push((p + dir.perp() * half, dir.perp()));
            shore.push((p - dir.perp() * half, -dir.perp()));
        }
        let mut worst = 0.0f32;
        for (p, out) in shore {
            let (dry, wet) = (p + out, p - out);
            assert!(
                drawn.at(dry.x, dry.y) > surface && drawn.at(wet.x, wet.y) < surface,
                "the waterline strays from the curve at {p}"
            );
            worst = worst.max((drawn.at(p.x, p.y) - surface).abs());
        }
        assert!(
            worst < 0.12,
            "the ground on the curve lies {worst} m off the surface"
        );
    }

    /// A void in a plateau: its floor sinks to the abyss's depth under the rim, and the
    /// ledge's walls end a little past where the abyss swallows them.
    #[test]
    fn a_void_sinks_under_its_ledges_and_their_faces_end_in_the_abyss() {
        use canopy_content::map::blocks::{Block, LEVEL_HEIGHT};
        let recipe: BlockLook = serde_json::from_value(serde_json::json!({
            "cliff": {"albedo": "a", "tile": 4, "roughness": 0.8}
        }))
        .unwrap();
        let mut blocks = kit::tests::coarse();
        // Low ground (level 1), so the sunken floor lies under the dry water's height too.
        for b in &mut blocks.columns {
            *b = Block::ground(1);
        }
        for z in 14..24 {
            for x in 14..24 {
                blocks.set(
                    x,
                    z,
                    Block {
                        kind: BlockKind::Void,
                        ..Block::default()
                    },
                );
            }
        }
        let blocks = blocks.refined(4);
        let mut terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let cells = classify(&blocks, terrain.span() as usize);
        abyss(&mut terrain, &blocks, &recipe);
        let heights = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let rim = LEVEL_HEIGHT;
        let a = recipe.abyss;
        assert_eq!(heights.vertex(18 * 4 + 2, 18 * 4 + 2), rim - a.depth);
        assert_eq!(
            heights.vertex(13 * 4 + 2, 18 * 4 + 2),
            rim,
            "the ledge keeps its top"
        );
        let water = Heights {
            bytes: &terrain.water_heights.0,
            side,
        };
        assert!(
            water.vertex(18 * 4 + 2, 18 * 4 + 2) < rim - a.depth,
            "no water in a void"
        );
        let (meshes, _, _, _, _, _, _) = cliffs(&heights, &heights, &cells, None, &recipe);
        let lowest = meshes[0]
            .vertices
            .iter()
            .map(|v| v.position[1])
            .fold(f32::MAX, f32::min);
        assert!(
            lowest > rim - a.fade - 1.6 && lowest < rim - a.fade,
            "the walls end at {lowest}"
        );
    }

    /// A plateau beside a slope sculpted down a level's floor (D122): the walls stand where
    /// the levels drop and nowhere on the slope, and their tops follow the sculpted lip.
    #[test]
    fn sculpted_slopes_make_no_walls_and_cliffs_keep_their_place() {
        use canopy_content::map::blocks::Block;
        let mut blocks = kit::tests::coarse();
        for z in 0..blocks.side as i32 {
            for x in 20..blocks.side as i32 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let mut blocks = blocks.refined(4);
        let walls = |blocks: &Blocks| {
            let terrain = blocks.terrain(128);
            let side = terrain.vertices() as usize;
            let base = Heights {
                bytes: &terrain.heights.0,
                side,
            };
            let cells = classify(blocks, terrain.span() as usize);
            let mut bytes = terrain.heights.0.clone();
            for (i, cm) in blocks.surface_offsets().iter().flatten().enumerate() {
                let h = f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
                    + f32::from(*cm) / 100.0;
                bytes[i * 4..i * 4 + 4].copy_from_slice(&h.to_le_bytes());
            }
            let surface = Heights {
                bytes: &bytes,
                side,
            };
            contours(&surface, &base, &cells, side, &|_| false)
                .into_iter()
                .map(|s| ((s.a + s.b) * 0.5, s.top[0]))
                .collect::<Vec<_>>()
        };
        let flat = walls(&blocks);
        // The lower level falls 4 m over 32 cells towards the cliff (its lip at corner 80,
        // shared by top and foot), and the upper one rises back from its lip.
        let n = blocks.corners();
        blocks.shape = Some(
            (0..n * n)
                .map(|k| {
                    let i = (k % n) as i32;
                    if i <= 80 {
                        -((i - 48).max(0) * 25 / 2) as i16
                    } else {
                        (-400 + (i - 80).min(16) * 25) as i16
                    }
                })
                .collect(),
        );
        let shaped = walls(&blocks);
        assert_eq!(shaped.len(), flat.len(), "no wall on the slope");
        for ((a, _), (b, top)) in flat.iter().zip(&shaped) {
            assert_eq!(a, b, "the cliff stays where the levels drop");
            // The lip lies 4 m under its level's 6 m: the wall's top too.
            assert!((top - 2.0).abs() < 0.6, "the wall's top at {top}");
        }
    }

    /// A slope region (D128) where a plateau's cliff was: no wall on its cells but where
    /// the cliff stands on above its flanks at its ends (D158), the cliff beyond its ends
    /// where it was.
    #[test]
    fn a_slope_region_makes_no_walls_and_the_cliff_beside_it_stays() {
        use canopy_content::map::blocks::{Block, BlockKind};
        let mut blocks = kit::tests::coarse();
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 20..side {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let walls = |blocks: &Blocks| {
            let blocks = &blocks.refined(4);
            let terrain = blocks.terrain(128);
            let side = terrain.vertices() as usize;
            let heights = Heights {
                bytes: &terrain.heights.0,
                side,
            };
            let cells = classify(blocks, terrain.span() as usize);
            contours(&heights, &heights, &cells, side, &|_| false)
                .into_iter()
                .map(|s| (s.a + s.b) * 0.5)
                .collect::<Vec<_>>()
        };
        let cliff = walls(&blocks);
        // The bank's last two columns rise into the plateau between rows 10 and 20.
        for z in 10..20 {
            for x in 18..20 {
                blocks.set(
                    x,
                    z,
                    Block {
                        kind: BlockKind::Slope,
                        ..Block::ground(1)
                    },
                );
            }
        }
        let sloped = walls(&blocks);
        let halo = MAP_HALO as f32;
        let within = |p: &Vec2| (10.0 * 4.0 - halo..20.0 * 4.0 - halo).contains(&p.y);
        assert!(cliff.iter().any(within), "a cliff stood there");
        let middle = |p: &Vec2| (11.0 * 4.0 - halo..19.0 * 4.0 - halo).contains(&p.y);
        assert!(
            !sloped.iter().any(|p| middle(p) && p.x < 20.0 * 4.0 - halo),
            "no wall on the hill"
        );
        assert!(
            sloped.iter().any(|p| within(p) && !middle(p)),
            "the cliff stands on above the hill's flanks at its ends"
        );
        let beyond = |p: &&Vec2| p.y < 9.0 * 4.0 - halo || p.y > 21.0 * 4.0 - halo;
        assert_eq!(
            cliff.iter().filter(beyond).count(),
            sloped.iter().filter(beyond).count(),
            "the cliff beyond its ends stays"
        );
    }
}
