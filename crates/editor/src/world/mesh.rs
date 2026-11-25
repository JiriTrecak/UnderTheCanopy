//! The block view's mesh (D80, D190): every block as a cube of flat colour, its top (a
//! sloped top for a ramp, on the hill for a slope (D128), two triangles for a cut), and
//! walls wherever it stands above its neighbour, split at every level so each cube reads
//! as a cube. Flat tops of one height and colour merge into rectangles, so a large map of
//! one-metre blocks stays a light mesh. A block a placed ramp (D160) reaches is drawn on
//! the ground the ramp makes. The heights are the ones the blocks give the map
//! (`Blocks::apply`), water drawn at its surface.

use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{
    BASE_HEIGHT, Block, BlockKind, Blocks, Cut, LEVEL_HEIGHT, RampPlane, VOID_HEIGHT,
};
use canopy_content::map::ramp::{Ground, MIDDLE, SPILL};
use canopy_content::map::slope::Slopes;
use canopy_render::blockout::{BlockVertex, BlockoutMesh};
use glam::Vec3;

/// No diagonal outline on this face.
const NO_DIAGONAL: f32 = 9.0;

fn linear(hex: u32) -> [f32; 3] {
    let c = |v: u32| ((v & 0xff) as f32 / 255.0).powf(2.2);
    [c(hex >> 16), c(hex >> 8), c(hex)]
}

/// A block's colour: ground by level (low greens through sand and rose to pale lilac at
/// the top), the other kinds their own.
pub fn color(block: Block) -> [f32; 3] {
    const LEVELS: [u32; 16] = [
        0x56683f, 0x6e874c, 0x91a75b, 0xb5bd6c, 0xcdc27f, 0xdbc697, 0xe6d3b1, 0xefe2cb, 0xe9cfc0,
        0xe0bcb4, 0xd5aab0, 0xc89cb0, 0xb99bbd, 0xc0b2d0, 0xd2c9e2, 0xe6e2f2,
    ];
    linear(match block.kind {
        BlockKind::Ground => LEVELS[(block.level as usize).min(LEVELS.len() - 1)],
        BlockKind::Ramp => 0xc8955a,
        BlockKind::Wall => 0x3f3a2b,
        BlockKind::Rock => 0x8c8b8e,
        BlockKind::Shallow => 0x71c1d6,
        BlockKind::Deep => 0x2e6fa4,
        BlockKind::Ice => 0xbfe3ee,
        BlockKind::Void => 0x16131d,
        BlockKind::Slope => 0xb9a46a,
    })
}

/// The height a block's top is drawn at (water at its surface).
pub fn top(block: Block) -> f32 {
    if block.kind == BlockKind::Void {
        return VOID_HEIGHT;
    }
    BASE_HEIGHT
        + block.level as f32 * LEVEL_HEIGHT
        + match block.kind {
            BlockKind::Shallow | BlockKind::Deep => -canopy_content::map::blocks::WATER_BELOW,
            BlockKind::Ice => -0.15,
            _ => 0.0,
        }
}

struct Builder {
    mesh: BlockoutMesh,
}

impl Builder {
    fn vertex(&mut self, p: Vec3, n: Vec3, color: [f32; 3], edge: [f32; 3]) -> u32 {
        self.mesh.vertices.push(BlockVertex {
            position: p.to_array(),
            normal: n.to_array(),
            color,
            edge,
        });
        self.mesh.vertices.len() as u32 - 1
    }

    fn triangle(&mut self, a: u32, b: u32, c: u32) {
        self.mesh.indices.extend_from_slice(&[a, b, c]);
    }

    /// A quad a–b–c–d (counter-clockwise from outside) with face coordinates.
    fn quad(&mut self, p: [Vec3; 4], n: Vec3, color: [f32; 3]) {
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        // In order, without a heap list: this runs for every face of a large map.
        let i =
            [0, 1, 2, 3].map(|k| self.vertex(p[k], n, color, [uv[k][0], uv[k][1], NO_DIAGONAL]));
        self.triangle(i[0], i[1], i[2]);
        self.triangle(i[0], i[2], i[3]);
    }

    /// A wall from `low` up to `high` along a→b (both heights per end), facing `n`, split
    /// at every level when it is level-flat so each cube shows its own face.
    fn wall(&mut self, a: Vec3, b: Vec3, low: [f32; 2], high: [f32; 2], n: Vec3, color: [f32; 3]) {
        if high[0] <= low[0] + 0.01 && high[1] <= low[1] + 0.01 {
            return;
        }
        let flat = (high[0] - high[1]).abs() < 0.01 && (low[0] - low[1]).abs() < 0.01;
        if !flat {
            self.quad(
                [
                    Vec3::new(a.x, low[0], a.z),
                    Vec3::new(b.x, low[1], b.z),
                    Vec3::new(b.x, high[1], b.z),
                    Vec3::new(a.x, high[0], a.z),
                ],
                n,
                color,
            );
            return;
        }
        let (mut y, top) = (low[0], high[0]);
        while y < top - 0.01 {
            let next =
                (((y - BASE_HEIGHT) / LEVEL_HEIGHT).floor() + 1.0) * LEVEL_HEIGHT + BASE_HEIGHT;
            let next = next.min(top);
            self.quad(
                [
                    Vec3::new(a.x, y, a.z),
                    Vec3::new(b.x, y, b.z),
                    Vec3::new(b.x, next, b.z),
                    Vec3::new(a.x, next, a.z),
                ],
                n,
                color,
            );
            y = next;
        }
    }
}

/// The four sides of a column: direction, and its two corners (u, v) in order around the
/// column seen from above (counter-clockwise looking down +y with x right, z down).
/// A side of a column: its outward direction and its two corners (u, v).
type Side = ((i32, i32), [(f32, f32); 2]);

const SIDES: [Side; 4] = [
    ((0, -1), [(1.0, 0.0), (0.0, 0.0)]),
    ((1, 0), [(1.0, 1.0), (1.0, 0.0)]),
    ((0, 1), [(0.0, 1.0), (1.0, 1.0)]),
    ((-1, 0), [(0.0, 0.0), (0.0, 1.0)]),
];

/// What the blocks' regions make: the ramps' planes, the slopes' surface and the placed
/// ramps' ground.
struct Regions {
    planes: Vec<Option<RampPlane>>,
    slopes: Option<Slopes>,
    ramps: Option<Ground>,
}

impl Regions {
    fn of(blocks: &Blocks) -> Self {
        Self {
            planes: blocks.ramp_planes(),
            slopes: blocks.slopes(),
            ramps: blocks.ramp_ground(),
        }
    }

    /// Whether a placed ramp's ground reaches block (`x`, `z`) (any of its corners).
    fn ramped(&self, x: i32, z: i32) -> bool {
        let Some(g) = &self.ramps else {
            return false;
        };
        (0..=1).any(|j| (0..=1).any(|i| g.at(x + i, z + j).is_some()))
    }

    /// The slope's height at vertex (`vx`, `vz`), if a slope joining two levels has it.
    fn slope(&self, vx: i32, vz: i32) -> Option<f32> {
        self.slopes.as_ref().and_then(|s| s.at(vx, vz))
    }
}

/// The height of block (`x`, `z`)'s top at its corner (`u`, `v`), on the side `side`
/// (the half that owns that side when the block is cut).
fn edge_height(
    blocks: &Blocks,
    regions: &Regions,
    x: i32,
    z: i32,
    side: (i32, i32),
    u: f32,
    v: f32,
) -> (f32, Block) {
    let size = blocks.side as i32;
    if x < 0 || z < 0 || x >= size || z >= size {
        return (BASE_HEIGHT - LEVEL_HEIGHT, Block::ground(0));
    }
    let block = blocks.at(x, z);
    if block.kind == BlockKind::Ramp {
        return (blocks.ramp_height(&regions.planes, x, z, u, v), block);
    }
    if block.kind == BlockKind::Slope && block.cut == Cut::None {
        let (vx, vz) = (x + u.round() as i32, z + v.round() as i32);
        return (regions.slope(vx, vz).unwrap_or(top(block)), block);
    }
    // A point just inside the side decides which half of a cut block owns it.
    let (su, sv) = (0.5 + side.0 as f32 * 0.49, 0.5 + side.1 as f32 * 0.49);
    let half = blocks.sample(x, z, su, sv);
    (top(half), half)
}

/// Rows of blocks a cached strip of the mesh holds (a whole number of [`TILE`]s).
const STRIP: i32 = 16;
/// Rows around a strip its faces depend on (a wall looks at its neighbour, whose cut
/// looks at its own neighbours).
const REACH: i32 = 2;
/// Blocks per side of the squares flat tops on sculpted ground merge within: the view
/// lays its tops over the shape at a corner every 4 m.
const TILE: i32 = 4;

/// The block view's mesh of `blocks`, built whole: what [`mesh_cached`] must equal.
#[cfg(test)]
fn mesh(blocks: &Blocks) -> BlockoutMesh {
    let _span = tracing::info_span!("blockout_mesh").entered();
    let regions = Regions::of(blocks);
    let side = blocks.side as i32;
    let mut out = BlockoutMesh::default();
    for k in 0..(side + STRIP - 1) / STRIP {
        let part = strip(blocks, &regions, k * STRIP, ((k + 1) * STRIP).min(side));
        let base = out.vertices.len() as u32;
        out.vertices.extend_from_slice(&part.vertices);
        out.indices.extend(part.indices.iter().map(|i| i + base));
    }
    out
}

/// The block view's mesh in strips of rows, each kept until the blocks it depends on
/// change: a stroke on a large map builds only the strips it touches
/// ([`mesh_cached`]).
#[derive(Default, Clone)]
pub struct MeshCache {
    strips: Vec<Strip>,
}

impl std::fmt::Debug for MeshCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeshCache")
            .field("strips", &self.strips.len())
            .finish()
    }
}

/// What a strip was built from: its rows' blocks, ramp planes, slope vertices, placed
/// ramps' vertices and sculpted corners.
type StripInputs = (
    Vec<Block>,
    Vec<Option<RampPlane>>,
    Option<Vec<f32>>,
    Option<Vec<(f32, bool)>>,
    Option<Vec<i16>>,
);

/// One strip: what it was built from, and its blocks' faces.
#[derive(Clone)]
struct Strip {
    inputs: StripInputs,
    faces: BlockoutMesh,
}

/// The same mesh as [`mesh`] (the same vertices in the same order), building again only
/// the strips whose blocks, ramp planes, slopes, placed ramps or shape changed since
/// `cache` last saw them.
pub fn mesh_cached(blocks: &Blocks, cache: &mut MeshCache) -> BlockoutMesh {
    let _span = tracing::info_span!("blockout_mesh").entered();
    let regions = Regions::of(blocks);
    let planes = &regions.planes;
    let side = blocks.side as i32;
    let strips = (side + STRIP - 1) / STRIP;
    if cache.strips.len() != strips as usize {
        cache.strips.clear();
    }
    let row = blocks.side as usize;
    let vertices = row + 1;
    // The vertices of rows `r0..r1` of blocks.
    let rows = |r0: usize, r1: usize, len: usize| r0 * vertices..((r1 + 1) * vertices).min(len);
    for k in 0..strips {
        let (z0, z1) = (k * STRIP, ((k + 1) * STRIP).min(side));
        let (r0, r1) = (
            (z0 - REACH).max(0) as usize,
            (z1 + REACH).min(side) as usize,
        );
        let inputs = (
            blocks.columns[r0 * row..r1 * row].to_vec(),
            planes[r0 * row..r1 * row].to_vec(),
            // The slopes' vertices under these rows (a slope's region reaches far).
            regions
                .slopes
                .as_ref()
                .map(|s| s.heights[rows(r0, r1, s.heights.len())].to_vec()),
            // The placed ramps' vertices under these rows.
            regions.ramps.as_ref().map(|g| {
                let range = rows(r0, r1, g.heights.len());
                g.heights[range.clone()]
                    .iter()
                    .copied()
                    .zip(g.replace[range].iter().copied())
                    .collect()
            }),
            // The sculpted corners under these rows (they decide what merges).
            blocks
                .shape
                .as_ref()
                .map(|cm| cm[rows(z0 as usize, z1 as usize, cm.len())].to_vec()),
        );
        if cache
            .strips
            .get(k as usize)
            .is_some_and(|strip| strip.inputs == inputs)
        {
            continue;
        }
        let strip = Strip {
            inputs,
            faces: strip(blocks, &regions, z0, z1),
        };
        match cache.strips.get_mut(k as usize) {
            Some(slot) => *slot = strip,
            None => cache.strips.push(strip),
        }
    }
    let mut out = BlockoutMesh::default();
    for part in cache.strips.iter().map(|s| &s.faces) {
        let base = out.vertices.len() as u32;
        out.vertices.extend_from_slice(&part.vertices);
        out.indices.extend(part.indices.iter().map(|i| i + base));
    }
    out
}

/// Whether block (`x`, `z`)'s top is one flat face of its colour (no ramp, hill, cut or
/// placed ramp), which merges with its neighbours'.
fn flat(blocks: &Blocks, regions: &Regions, x: i32, z: i32) -> bool {
    let block = blocks.at(x, z);
    block.cut == Cut::None
        && block.kind != BlockKind::Ramp
        && block.kind != BlockKind::Slope
        && !regions.ramped(x, z)
}

/// What a flat top merges by: its height, its colour, and on sculpted ground its tile.
type Key = (u32, [u32; 3], Option<(i32, i32)>);

/// Rows `z0..z1`'s faces: the flat tops merged into rectangles of one height and colour
/// (within a [`TILE`] on sculpted ground, so the shape still lifts them), then every other
/// top and the walls block by block.
fn strip(blocks: &Blocks, regions: &Regions, z0: i32, z1: i32) -> BlockoutMesh {
    let mut b = Builder {
        mesh: BlockoutMesh::default(),
    };
    let side = blocks.side as i32;
    let corners = side + 1;
    let shaped = |x: i32, z: i32| {
        blocks.shape.as_ref().is_some_and(|cm| {
            (0..=1).any(|j| (0..=1).any(|i| cm[((z + j) * corners + x + i) as usize] != 0))
        })
    };
    let key = |x: i32, z: i32| -> Option<Key> {
        if !flat(blocks, regions, x, z) {
            return None;
        }
        let block = blocks.at(x, z);
        let tile = shaped(x, z).then_some((x.div_euclid(TILE), z.div_euclid(TILE)));
        Some((top(block).to_bits(), color(block).map(f32::to_bits), tile))
    };
    let halo = MAP_HALO as f32;
    // A rectangle of flat tops: blocks `x0..=x1`, rows `za..=zb`.
    let rect = |b: &mut Builder, x0: i32, x1: i32, za: i32, zb: i32, k: Key| {
        let y = f32::from_bits(k.0);
        let c = k.1.map(f32::from_bits);
        let (ax, bx) = (x0 as f32 - halo, (x1 + 1) as f32 - halo);
        let (az, bz) = (za as f32 - halo, (zb + 1) as f32 - halo);
        b.quad(
            [
                Vec3::new(ax, y, az),
                Vec3::new(ax, y, bz),
                Vec3::new(bx, y, bz),
                Vec3::new(bx, y, az),
            ],
            Vec3::Y,
            c,
        );
    };
    // Each row's runs of one key, merged down the rows while a run stays the same.
    let mut open: Vec<(i32, i32, Key, i32)> = Vec::new();
    for z in z0..z1 {
        let mut runs: Vec<(i32, i32, Key)> = Vec::new();
        for x in 0..side {
            let Some(k) = key(x, z) else { continue };
            match runs.last_mut() {
                Some((_, x1, last)) if *x1 == x - 1 && *last == k => *x1 = x,
                _ => runs.push((x, x, k)),
            }
        }
        let mut next = Vec::with_capacity(runs.len());
        let mut kept = vec![false; open.len()];
        for (x0, x1, k) in runs {
            match open
                .iter()
                .position(|&(a, c, o, _)| (a, c, o) == (x0, x1, k))
            {
                Some(i) if !kept[i] => {
                    kept[i] = true;
                    next.push(open[i]);
                }
                _ => next.push((x0, x1, k, z)),
            }
        }
        for (i, &(x0, x1, k, za)) in open.iter().enumerate() {
            if !kept[i] {
                rect(&mut b, x0, x1, za, z - 1, k);
            }
        }
        open = next;
    }
    for (x0, x1, k, za) in open {
        rect(&mut b, x0, x1, za, z1 - 1, k);
    }
    for z in z0..z1 {
        for x in 0..side {
            column(&mut b, blocks, regions, x, z);
        }
    }
    b.mesh
}

/// The ground at vertex (`vx`, `vz`) as block (`x`, `z`) has it, with what a placed ramp
/// makes there (D160).
fn ramped_height(blocks: &Blocks, regions: &Regions, x: i32, z: i32, vx: i32, vz: i32) -> f32 {
    // The block's own top nearest the vertex (the half of a cut that owns it).
    let (u, v) = ((vx - x) as f32, (vz - z) as f32);
    let own = top(blocks.sample(x, z, u.clamp(0.1, 0.9), v.clamp(0.1, 0.9)));
    match &regions.ramps {
        Some(g) => g.over(vx, vz, own),
        None => own,
    }
}

/// A block a placed ramp reaches (D160): its top on the ground the ramp makes (its middle
/// in a ramp's colour, its spill a hill's), and its sides wherever it stands above its
/// neighbour.
fn ramped_column(b: &mut Builder, blocks: &Blocks, regions: &Regions, x: i32, z: i32) {
    let halo = MAP_HALO as f32;
    let up = Vec3::Y;
    let block = blocks.at(x, z);
    let ground = regions.ramps.as_ref();
    let h = |vx: i32, vz: i32| ramped_height(blocks, regions, x, z, vx, vz);
    let at = |vx: i32, vz: i32, y: f32| Vec3::new(vx as f32 - halo, y, vz as f32 - halo);
    let p = [(0, 0), (0, 1), (1, 1), (1, 0)].map(|(i, j)| at(x + i, z + j, h(x + i, z + j)));
    let n = (p[2] - p[0]).cross(p[3] - p[1]).normalize_or(up);
    let n = if n.y < 0.0 { -n } else { n };
    let cell = blocks.sample(x, z, 0.5, 0.5);
    let kind = match ground.map_or(0, |g| g.cell(x, z)) {
        MIDDLE => BlockKind::Ramp,
        SPILL => BlockKind::Slope,
        _ => cell.kind,
    };
    b.quad(p, n, color(Block { kind, ..cell }));
    // The sides, against the neighbour's ground there.
    for ((dx, dz), [ca, cb]) in SIDES {
        let (a, c) = (
            (x + ca.0 as i32, z + ca.1 as i32),
            (x + cb.0 as i32, z + cb.1 as i32),
        );
        let (ha, hb) = (h(a.0, a.1), h(c.0, c.1));
        let (la, lb) = (
            ramped_height(blocks, regions, x + dx, z + dz, a.0, a.1),
            ramped_height(blocks, regions, x + dx, z + dz, c.0, c.1),
        );
        b.wall(
            at(a.0, a.1, 0.0),
            at(c.0, c.1, 0.0),
            [la.min(ha), lb.min(hb)],
            [ha, hb],
            Vec3::new(dx as f32, 0.0, dz as f32),
            color(block),
        );
    }
}

/// Block (`x`, `z`)'s top, unless it is flat (the strip merges those), and the walls
/// where it stands above its neighbours.
fn column(b: &mut Builder, blocks: &Blocks, regions: &Regions, x: i32, z: i32) {
    if regions.ramped(x, z) {
        return ramped_column(b, blocks, regions, x, z);
    }
    let halo = MAP_HALO as f32;
    let up = Vec3::Y;
    let block = blocks.at(x, z);
    let (x0, z0) = (x as f32 - halo, z as f32 - halo);
    let at = |u: f32, v: f32, y: f32| Vec3::new(x0 + u, y, z0 + v);
    let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    // The top.
    if block.kind == BlockKind::Ramp {
        let h = corners.map(|(u, v)| edge_height(blocks, regions, x, z, (0, 0), u, v).0);
        let p: [Vec3; 4] = std::array::from_fn(|k| at(corners[k].0, corners[k].1, h[k]));
        let n = (p[2] - p[0]).cross(p[1] - p[3]).normalize_or(up);
        let n = if n.y < 0.0 { -n } else { n };
        b.quad([p[0], p[3], p[2], p[1]], n, color(block));
    } else if block.kind == BlockKind::Slope && block.cut == Cut::None {
        // The hill on the slope's own vertices.
        let fallback = top(block);
        let p: [Vec3; 4] = std::array::from_fn(|k| {
            let (u, v) = corners[k];
            let y = regions
                .slope(x + u as i32, z + v as i32)
                .unwrap_or(fallback);
            at(u, v, y)
        });
        let n = (p[2] - p[0]).cross(p[1] - p[3]).normalize_or(up);
        let n = if n.y < 0.0 { -n } else { n };
        b.quad([p[0], p[3], p[2], p[1]], n, color(block));
    } else if let Some((cx, cz)) = block.cut.corner() {
        let fill = blocks.sample(x, z, 0.5 + cx as f32 * 0.45, 0.5 + cz as f32 * 0.45);
        let own = Block {
            cut: Cut::None,
            ..block
        };
        // Triangles: the cut corner and its two neighbours belong to the fill.
        let corner = corners
            .iter()
            .position(|&(u, v)| (u > 0.5) == (cx > 0) && (v > 0.5) == (cz > 0))
            .unwrap_or(0);
        let (a, c) = ((corner + 1) % 4, (corner + 3) % 4);
        let o = (corner + 2) % 4;
        let diag = |u: f32, v: f32| {
            let p = if cx < 0 { 1.0 - u } else { u };
            let q = if cz < 0 { 1.0 - v } else { v };
            p + q - 1.0
        };
        for (half, idx) in [(own, [a, o, c]), (fill, [corner, a, c])] {
            let y = top(half);
            let ids = idx.map(|k| {
                let (u, v) = corners[k];
                b.vertex(at(u, v, y), up, color(half), [u, v, diag(u, v)])
            });
            b.triangle(ids[0], ids[2], ids[1]);
        }
        // The diagonal wall between the halves.
        let (ya, yb) = (top(own), top(fill));
        if (ya - yb).abs() > 0.01 {
            let (pa, pb) = (corners[a], corners[c]);
            let (hi, lo, hi_block) = if ya > yb {
                (ya, yb, own)
            } else {
                (yb, ya, fill)
            };
            let towards_fill = Vec3::new(cx as f32, 0.0, cz as f32).normalize();
            let n = if ya > yb { towards_fill } else { -towards_fill };
            b.wall(
                at(pa.0, pa.1, 0.0),
                at(pb.0, pb.1, 0.0),
                [lo, lo],
                [hi, hi],
                n,
                color(hi_block),
            );
        }
    }
    // Walls where this block stands above its neighbour.
    for ((dx, dz), [ca, cb]) in SIDES {
        let (ha, mine) = edge_height(blocks, regions, x, z, (dx, dz), ca.0, ca.1);
        let (hb, _) = edge_height(blocks, regions, x, z, (dx, dz), cb.0, cb.1);
        // The neighbour's matching corners on its far side.
        let (na, nb) = (
            (ca.0 - dx as f32, ca.1 - dz as f32),
            (cb.0 - dx as f32, cb.1 - dz as f32),
        );
        let (la, _) = edge_height(blocks, regions, x + dx, z + dz, (-dx, -dz), na.0, na.1);
        let (lb, _) = edge_height(blocks, regions, x + dx, z + dz, (-dx, -dz), nb.0, nb.1);
        b.wall(
            at(ca.0, ca.1, 0.0),
            at(cb.0, cb.1, 0.0),
            [la.min(ha), lb.min(hb)],
            [ha, hb],
            Vec3::new(dx as f32, 0.0, dz as f32),
            color(mine),
        );
    }
}

/// The pathing view's mesh: every cell of the playable map flat at its height, green where
/// ground units can walk (open, with a neighbour within a climbable step, as the
/// simulation moves them) and grey where they cannot, each outlined; walls where a cell
/// stands above its neighbour, grey where the step is too high to climb.
pub fn pathing(terrain: &canopy_sim::terrain::Terrain) -> BlockoutMesh {
    use canopy_sim::terrain::MAX_GROUND_STEP_CM;
    let size = terrain.size() as i64;
    let heights = terrain.heights();
    let open = terrain.walkable_cells();
    let at = |x: i64, z: i64| terrain.cell(x, z);
    let step = |a: usize, b: usize| {
        open[b] && (i32::from(heights[a]) - i32::from(heights[b])).abs() <= MAX_GROUND_STEP_CM
    };
    let pathable: Vec<bool> = (0..size * size)
        .map(|i| {
            let (x, z) = (i % size, i / size);
            let i = i as usize;
            open[i]
                && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .filter_map(|(dx, dz)| at(x + dx, z + dz))
                    .any(|j| step(i, j))
        })
        .collect();
    let (green, grey) = (linear(0x6cc35f), linear(0x9a9aa2));
    let shade = |c: [f32; 3]| c.map(|v| v * 0.62);
    let mut b = Builder {
        mesh: BlockoutMesh {
            vertices: Vec::new(),
            indices: Vec::new(),
        },
    };
    let y = |i: usize| f32::from(heights[i]) / 100.0;
    for z in 0..size {
        for x in 0..size {
            let i = (z * size + x) as usize;
            let color = if pathable[i] { green } else { grey };
            let (x0, z0, h) = (x as f32, z as f32, y(i));
            b.quad(
                [
                    Vec3::new(x0, h, z0 + 1.0),
                    Vec3::new(x0 + 1.0, h, z0 + 1.0),
                    Vec3::new(x0 + 1.0, h, z0),
                    Vec3::new(x0, h, z0),
                ],
                Vec3::Y,
                color,
            );
            // Walls down to each lower neighbour (and at the map's edges): grey where the
            // step is too high to climb.
            for (dx, dz) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let next = at(x + dx, z + dz);
                let low = next.map_or(h - 0.5, y);
                let barrier = next.is_none_or(|j| {
                    (i32::from(heights[i]) - i32::from(heights[j])).abs() > MAX_GROUND_STEP_CM
                });
                let wall = if barrier { grey } else { color };
                if low >= h - 0.01 {
                    continue;
                }
                let (a, c, n) = match (dx, dz) {
                    (1, _) => (
                        Vec3::new(x0 + 1.0, 0.0, z0 + 1.0),
                        Vec3::new(x0 + 1.0, 0.0, z0),
                        Vec3::X,
                    ),
                    (-1, _) => (
                        Vec3::new(x0, 0.0, z0),
                        Vec3::new(x0, 0.0, z0 + 1.0),
                        -Vec3::X,
                    ),
                    (_, 1) => (
                        Vec3::new(x0, 0.0, z0 + 1.0),
                        Vec3::new(x0 + 1.0, 0.0, z0 + 1.0),
                        Vec3::Z,
                    ),
                    _ => (
                        Vec3::new(x0 + 1.0, 0.0, z0),
                        Vec3::new(x0, 0.0, z0),
                        -Vec3::Z,
                    ),
                };
                b.quad(
                    [
                        Vec3::new(a.x, low, a.z),
                        Vec3::new(c.x, low, c.z),
                        Vec3::new(c.x, h, c.z),
                        Vec3::new(a.x, h, a.z),
                    ],
                    n,
                    shade(wall),
                );
            }
        }
    }
    b.mesh
}

/// The block view's mesh laid over the blocks' sculpted shape (D122): every vertex lifted
/// by its corners' offsets, bilinear (walls keep their height, since top and foot share a
/// corner), and the tops lit by their slope.
pub fn sculpt(mesh: &mut BlockoutMesh, blocks: &Blocks) {
    let Some(cm) = blocks.shape_normalised() else {
        return;
    };
    if cm.iter().all(|&v| v == 0) {
        return;
    }
    let _span = tracing::info_span!("blockout_sculpt").entered();
    let n = blocks.corners() as i32;
    let b = canopy_content::map::shape::SHAPE_STEP as f32;
    let halo = MAP_HALO as f32;
    let at = |i: i32, j: i32| f32::from(cm[(j.clamp(0, n - 1) * n + i.clamp(0, n - 1)) as usize]);
    let lift = |x: f32, z: f32| {
        let (fx, fz) = ((x + halo) / b, (z + halo) / b);
        let (i, j) = (fx.floor() as i32, fz.floor() as i32);
        let (u, v) = (fx - i as f32, fz - j as f32);
        ((at(i, j) * (1.0 - u) + at(i + 1, j) * u) * (1.0 - v)
            + (at(i, j + 1) * (1.0 - u) + at(i + 1, j + 1) * u) * v)
            / 100.0
    };
    let tops: Vec<bool> = mesh.vertices.iter().map(|v| v.normal[1] > 0.99).collect();
    for v in &mut mesh.vertices {
        v.position[1] += lift(v.position[0], v.position[2]);
    }
    for t in mesh.indices.chunks_exact(3) {
        let [a, c, d] = [t[0] as usize, t[1] as usize, t[2] as usize];
        if !(tops[a] && tops[c] && tops[d]) {
            continue;
        }
        let p = |k: usize| Vec3::from_array(mesh.vertices[k].position);
        let mut normal = (p(c) - p(a)).cross(p(d) - p(a)).normalize_or(Vec3::Y);
        if normal.y < 0.0 {
            normal = -normal;
        }
        for k in [a, c, d] {
            mesh.vertices[k].normal = normal.to_array();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Strokes of every kind, cut, ramp and shape: the strips kept between them make the
    /// same mesh as building it whole.
    #[test]
    fn the_cached_mesh_is_the_whole_mesh() {
        let mut seed = 0x2545_f491_u32;
        let mut next = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let kinds = BlockKind::ALL;
        // Six strips, halo included.
        let mut blocks = Blocks::flat(64);
        let n = blocks.corners();
        blocks.shape = Some(vec![0; n * n]);
        let mut cache = MeshCache::default();
        assert!(mesh_cached(&blocks, &mut cache) == mesh(&blocks));
        for stroke in 0..60 {
            let (x, z) = (next(blocks.side) as i32, next(blocks.side) as i32);
            if stroke % 4 == 3 {
                // A sculpted corner.
                let i = (z as usize) * n + x as usize;
                blocks.shape.as_mut().unwrap()[i] = next(300) as i16;
            } else {
                let (w, h) = (1 + next(8) as i32, 1 + next(8) as i32);
                let block = Block {
                    level: next(16) as u8,
                    kind: kinds[next(9) as usize],
                    cut: Cut::from_u8(next(5) as u8),
                    ramp: next(9) as u8,
                    style: next(3) as u8,
                };
                for dz in 0..h {
                    for dx in 0..w {
                        blocks.set(x + dx, z + dz, block);
                    }
                }
            }
            assert!(
                mesh_cached(&blocks, &mut cache) == mesh(&blocks),
                "after stroke {stroke}"
            );
        }
    }

    /// Flat ground of one level is a handful of faces, not one per block; a raised square
    /// keeps its own top and its walls.
    #[test]
    fn flat_tops_merge() {
        let mut blocks = Blocks::flat(128);
        let quads = |blocks: &Blocks| mesh(blocks).indices.len() / 6;
        let side = blocks.side as usize;
        let strips = side.div_ceil(STRIP as usize);
        // One top a strip, and the walls down the map's edge, a block wide and two levels
        // deep.
        let flat = quads(&blocks);
        assert_eq!(flat, strips + 8 * side);
        for z in 40..44 {
            for x in 40..44 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        // The raised square's top, its four sides of four walls, and its strip's ground
        // round it in four rectangles instead of one.
        assert_eq!(quads(&blocks), flat + 1 + 16 + 3);
    }
}
