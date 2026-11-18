//! A map's blockout (D80, D190): the map authored as blocks, one per cell, stacked in whole
//! cliff levels, from which its heights, water and closed cells are made. The simulation
//! never reads the blocks, only what they make, so a map plays the same however the look
//! generated from them changes.
//!
//! `terrain/blocks.grid` holds one 4-byte sample per cell (halo included): level, kind,
//! diagonal cut with a ramp's direction in its high half, and the face style its cliffs
//! take. Blocks run from world −[`MAP_HALO`], a cell apart; a 480-cell map is 512 × 512
//! blocks. A block's cut runs a diagonal across its cell, so outlines step at 45° a metre
//! at a time.
//!
//! A ramp is a region: connected ramp blocks of one level and one direction slope as one
//! plane, falling one level along their direction across the whole region, so ramps can be
//! wide, long and diagonal.
//!
//! A slope (D128, [`super::slope`]) is a region too: connected slope blocks rise as a
//! smooth hill from the lowest level round them to the highest, with no wall.
//!
//! Ramps placed as objects (D160, [`super::ramp`]) lie over the blocks: their ground is
//! made from them, the blocks under them unchanged.

use super::{DRY_WATER_HEIGHT, MAP_HALO, TerrainData, grid::Grid};

/// Height of one level in metres (one cliff level).
pub const LEVEL_HEIGHT: f32 = 3.0;
/// The highest level: sixteen in all, as Warcraft III's cliffs (heights stay within the
/// map's range).
pub const MAX_LEVEL: u8 = 15;
/// Ground at level 0 stands at this height, so water can lie below it.
pub const BASE_HEIGHT: f32 = 0.0;
/// Where the simulation finds the ground of a void, whatever its block's level: a level
/// under the lowest ground, so sight passes over it as over low ground and a void never
/// lifts the ledges round it.
pub const VOID_HEIGHT: f32 = BASE_HEIGHT - LEVEL_HEIGHT;
/// How far every water surface lies under its block's level: a quarter of a level,
/// shallow and deep alike, on every level (D141). The ground meets it the same way
/// everywhere; nothing about a water body depends on its level.
pub const WATER_BELOW: f32 = LEVEL_HEIGHT * 0.25;
/// How deep shallow water stands over its bed (wading depth).
pub const SHALLOW_DEPTH: f32 = 0.5;
/// How deep a deep water's bed lies under its block's level: one level, so a shore into
/// deep water is an ordinary one-level wall with the water over its lower part (D141).
pub const DEEP_BED: f32 = LEVEL_HEIGHT;

/// What a block is for play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum BlockKind {
    /// Walkable ground at the block's level.
    #[default]
    Ground = 0,
    /// A slope from the block's level down one level, towards its lower neighbour.
    Ramp = 1,
    /// Impassable forest floor (the dark frame).
    Wall = 2,
    /// Impassable rock.
    Rock = 3,
    /// Water units can wade, its bed just under the level.
    Shallow = 4,
    /// Deep water nothing walks through.
    Deep = 5,
    /// Frozen water: walkable ice just under the block's level.
    Ice = 6,
    /// A bottomless chasm: impassable and unbuildable, with no ground drawn; the ledges
    /// round it fall into the biome's abyss. Its level does not matter.
    Void = 7,
    /// A natural hill (D128): walkable ground rising smoothly from the lowest level round
    /// its region to the highest, with no wall.
    Slope = 8,
}

impl BlockKind {
    pub const ALL: [BlockKind; 9] = [
        BlockKind::Ground,
        BlockKind::Ramp,
        BlockKind::Wall,
        BlockKind::Rock,
        BlockKind::Shallow,
        BlockKind::Deep,
        BlockKind::Ice,
        BlockKind::Void,
        BlockKind::Slope,
    ];

    pub fn from_u8(v: u8) -> Self {
        Self::ALL.get(v as usize).copied().unwrap_or_default()
    }

    pub fn name(self) -> &'static str {
        match self {
            BlockKind::Ground => "Ground",
            BlockKind::Ramp => "Ramp",
            BlockKind::Wall => "Forest floor",
            BlockKind::Rock => "Rock",
            BlockKind::Shallow => "Shallow water",
            BlockKind::Deep => "Deep water",
            BlockKind::Ice => "Ice",
            BlockKind::Void => "Void",
            BlockKind::Slope => "Slope",
        }
    }

    /// Nothing walks or builds here.
    pub fn closed(self) -> bool {
        matches!(self, BlockKind::Wall | BlockKind::Rock | BlockKind::Void)
    }

    /// Closed ground that is still ground, the frame the generator dresses (forest floor,
    /// rock): every closed kind but the void.
    pub fn frame(self) -> bool {
        matches!(self, BlockKind::Wall | BlockKind::Rock)
    }

    pub fn water(self) -> bool {
        matches!(self, BlockKind::Shallow | BlockKind::Deep)
    }

    /// A kind whose surface its region makes (ramps, slopes): cells painted over it keep
    /// it.
    pub fn sloped(self) -> bool {
        matches!(self, BlockKind::Ramp | BlockKind::Slope)
    }
}

/// Which corner of a block a diagonal cut removes: that triangle takes the level and kind
/// of the neighbours beside it, so outlines can run at 45°.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Cut {
    #[default]
    None = 0,
    /// −x −z.
    NorthWest = 1,
    /// +x −z.
    NorthEast = 2,
    /// +x +z.
    SouthEast = 3,
    /// −x +z.
    SouthWest = 4,
}

impl Cut {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Cut::NorthWest,
            2 => Cut::NorthEast,
            3 => Cut::SouthEast,
            4 => Cut::SouthWest,
            _ => Cut::None,
        }
    }

    /// The cut corner's direction (−1 or +1 on x and z).
    pub fn corner(self) -> Option<(i32, i32)> {
        match self {
            Cut::None => None,
            Cut::NorthWest => Some((-1, -1)),
            Cut::NorthEast => Some((1, -1)),
            Cut::SouthEast => Some((1, 1)),
            Cut::SouthWest => Some((-1, 1)),
        }
    }

    /// Whether a point at (`u`, `v`) within the block (0 to 1 each) lies in the cut triangle.
    pub fn removes(self, u: f32, v: f32) -> bool {
        let Some((cx, cz)) = self.corner() else {
            return false;
        };
        let a = if cx < 0 { 1.0 - u } else { u };
        let b = if cz < 0 { 1.0 - v } else { v };
        a + b > 1.0
    }
}

/// The eight ways a ramp can fall, clockwise from +x (east); a ramp's direction byte is
/// one of these plus one, or 0 for a ramp that finds its own way down.
pub const RAMP_DIRECTIONS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];

/// The ramp direction byte (1–8) nearest a vector, 0 when it is zero.
pub fn ramp_direction(dx: f32, dz: f32) -> u8 {
    if dx == 0.0 && dz == 0.0 {
        return 0;
    }
    let a = dz.atan2(dx).rem_euclid(std::f32::consts::TAU);
    ((a / std::f32::consts::FRAC_PI_4).round() as u8 % 8) + 1
}
/// One block: a column of ground one cell across.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Block {
    pub level: u8,
    pub kind: BlockKind,
    pub cut: Cut,
    /// For a ramp: which way it falls (1–8, [`RAMP_DIRECTIONS`]), or 0 to find its own.
    pub ramp: u8,
    /// The face style of the cliffs below this block (0: the biome's cliff; otherwise one
    /// of the biome's faces, from 1).
    pub style: u8,
}

impl Block {
    pub fn ground(level: u8) -> Self {
        Self {
            level,
            ..Self::default()
        }
    }

    /// How high the block stands, for comparing blocks: its level, and a void under every
    /// level.
    pub fn depth(self) -> i32 {
        match self.kind {
            BlockKind::Void => -1,
            _ => i32::from(self.level),
        }
    }
}

/// A map's blocks: one per cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blocks {
    /// Blocks (cells) per side, halo included.
    pub side: u32,
    /// Row by row from the halo's corner.
    pub columns: Vec<Block>,
    /// The sculpted ground (D122, [`super::shape`]): centimetres at every cell corner
    /// (D190) (`(side + 1)²`), when the map has a shape.
    pub shape: Option<Vec<i16>>,
    /// The ramps placed on them (D160, [`super::ramp`]), in the order they were laid.
    pub ramps: Vec<super::ramp::Ramp>,
    /// The outlines laid over them (D191, [`super::outline`]), the last on top: `columns`
    /// holds what they made of `base`.
    pub outlines: Vec<super::outline::Outline>,
    /// The lakes, ramps on outlines, rivers and hills over them (D191,
    /// [`super::curves`]).
    pub curves: super::curves::Curves,
    /// The base layer under the outlines and rivers (what the cell tools painted), while
    /// the map has any.
    pub base: Option<Vec<Block>>,
}

/// What the blocks' regions make before their vertices are: the ramps' planes, the
/// slopes' surface, the placed ramps' ground and the lakes' and rivers' own water.
struct Made {
    planes: Vec<Option<RampPlane>>,
    slopes: Option<super::slope::Slopes>,
    ramps: Option<super::ramp::Ground>,
    water: Option<super::curves::FreeWater>,
}

/// One ramp region's plane: heights fall one level from `s0` to `s1` along `dir` (in
/// cells from the halo's corner).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RampPlane {
    pub dir: [f32; 2],
    pub s0: f32,
    pub s1: f32,
}

impl RampPlane {
    /// How far down the ramp a point is (0 at the top, 1 at the foot), in cells.
    pub fn fall(&self, cx: f32, cz: f32) -> f32 {
        let s = cx * self.dir[0] + cz * self.dir[1];
        ((s - self.s0) / (self.s1 - self.s0).max(0.01)).clamp(0.0, 1.0)
    }
}

/// Where a vertex lies in each of the four blocks round it: (block x, block z, u, v), the
/// block's corner (0 or 1 each).
fn round_vertex(vx: i32, vz: i32) -> [(i32, i32, f32, f32); 4] {
    [
        (vx - 1, vz - 1, 1.0, 1.0),
        (vx, vz - 1, 0.0, 1.0),
        (vx - 1, vz, 1.0, 0.0),
        (vx, vz, 0.0, 0.0),
    ]
}

/// A block's corner `c` (0 or 1) nudged just inside it, so a cut's diagonal edge is exact.
fn inside(c: f32) -> f32 {
    c.clamp(0.02, 0.98)
}

impl Blocks {
    /// Flat ground at level 1 for a map of `size` cells (level 0 stays free for water and
    /// hollows below the plain).
    pub fn flat(size: u32) -> Self {
        let side = size + 2 * MAP_HALO;
        Self {
            side,
            columns: vec![Block::ground(1); (side * side) as usize],
            shape: None,
            ramps: Vec::new(),
            outlines: Vec::new(),
            curves: Default::default(),
            base: None,
        }
    }

    /// These blocks made finer, each `factor` × `factor` blocks of a grid `factor` times
    /// as fine (its shape and ramps left out): a cut block's diagonal runs through the
    /// blocks on it, which keep its cut, and the blocks on its cut side take what the cut
    /// gave. How importers lay out coarse blocks (and how maps of 4 m blocks became maps of
    /// 1 m blocks, D190).
    pub fn refined(&self, factor: u32) -> Self {
        let f = factor.max(1) as i32;
        let side = self.side as i32 * f;
        let mut columns = Vec::with_capacity((side * side) as usize);
        for z in 0..side {
            for x in 0..side {
                let (cx, cz, i, j) = (x / f, z / f, x % f, z % f);
                let block = self.at(cx, cz);
                let (u, v) = ((i as f32 + 0.5) / f as f32, (j as f32 + 0.5) / f as f32);
                columns.push(match block.cut.corner() {
                    // How far from the cut corner's opposite the fine block lies.
                    Some((kx, kz)) => {
                        let a = if kx < 0 { f - 1 - i } else { i };
                        let b = if kz < 0 { f - 1 - j } else { j };
                        match (a + b).cmp(&(f - 1)) {
                            std::cmp::Ordering::Less => Block {
                                cut: Cut::None,
                                ..block
                            },
                            std::cmp::Ordering::Equal => block,
                            std::cmp::Ordering::Greater => self.sample(cx, cz, u, v),
                        }
                    }
                    None => block,
                });
            }
        }
        Self {
            side: side as u32,
            columns,
            shape: None,
            ramps: Vec::new(),
            outlines: Vec::new(),
            curves: Default::default(),
            base: None,
        }
    }

    /// The blocks of a map's terrain, when it has blocks.
    pub fn of(terrain: &TerrainData) -> Option<Result<Self, String>> {
        let grid = terrain.blocks.as_ref()?;
        Some(Self::decode(grid, terrain.size).and_then(|mut blocks| {
            if let Some(shape) = &terrain.shape {
                blocks.shape = Some(super::shape::decode(shape, terrain.size)?);
            }
            blocks.ramps = terrain.ramps.clone();
            blocks.outlines = terrain.outlines.clone();
            blocks.curves = terrain.curves.clone();
            if let Some(base) = &terrain.blocks_base {
                blocks.base = Some(Self::decode(base, terrain.size)?.columns);
            }
            Ok(blocks)
        }))
    }

    pub fn decode(grid: &Grid, size: u32) -> Result<Self, String> {
        let side = size + 2 * MAP_HALO;
        let bytes = grid.exactly((side * side * 4) as usize)?;
        Ok(Self {
            side,
            columns: bytes
                .chunks_exact(4)
                .map(|b| Block {
                    level: b[0].min(MAX_LEVEL),
                    kind: BlockKind::from_u8(b[1]),
                    cut: Cut::from_u8(b[2] & 0x0f),
                    ramp: (b[2] >> 4).min(8),
                    style: b[3],
                })
                .collect(),
            shape: None,
            ramps: Vec::new(),
            outlines: Vec::new(),
            curves: Default::default(),
            base: None,
        })
    }

    pub fn encode(&self) -> Grid {
        encode_columns(&self.columns)
    }

    /// Whether curves are laid over a base layer: outlines or rivers (D191).
    pub fn has_layers(&self) -> bool {
        !self.outlines.is_empty() || !self.curves.rivers.is_empty()
    }

    /// Lays the outlines (with their lakes) and the rivers over the base layer (or, the
    /// first time, over the blocks as they are) into the blocks (D191); without any the
    /// base layer becomes the blocks again.
    pub fn lay_outlines(&mut self) {
        let fits = |b: &Vec<Block>| b.len() == self.columns.len();
        let base = self
            .base
            .take()
            .filter(fits)
            .unwrap_or_else(|| self.columns.clone());
        if self.has_layers() {
            self.columns = super::curves::lay(&self.outlines, &self.curves, &base, self.side);
            self.base = Some(base);
        } else {
            self.columns = base;
        }
    }

    /// After an edit of blocks that held `prior` (the same map): the cells the edit
    /// changed go into the base layer, unless an outline or river holds them (an edit
    /// there stays under it), and the outlines and rivers are laid over the base again;
    /// ramps on an outline that gained or lost points keep their place, and the hills'
    /// part of the shape follows the hills (D191). Blocks without any before or after are
    /// left as they are.
    pub fn settle_outlines(&mut self, prior: &Blocks) {
        super::curves::follow(&prior.outlines, &self.outlines, &mut self.curves.ramps);
        self.curves.prune(&self.outlines);
        self.settle_layers(prior);
        if !self.curves.hills.is_empty() || !prior.curves.hills.is_empty() {
            self.settle_hills(prior);
        }
    }

    fn settle_layers(&mut self, prior: &Blocks) {
        if !self.has_layers() && self.base.is_none() && prior.base.is_none() {
            return;
        }
        let same = prior.side == self.side && prior.columns.len() == self.columns.len();
        if !same {
            return self.lay_outlines();
        }
        let under = prior
            .base
            .as_ref()
            .filter(|b| b.len() == prior.columns.len())
            .unwrap_or(&prior.columns);
        let mut base = under.clone();
        for (i, (&was, &now)) in prior.columns.iter().zip(&self.columns).enumerate() {
            if was == now {
                continue;
            }
            let below = under[i];
            if was == below {
                base[i] = now;
            } else if (Block {
                cut: below.cut,
                ..was
            }) == below
            {
                // A base cell an outline's curve cut: the edit keeps the base's own cut
                // unless it changed the cut itself.
                base[i] = if now.cut == was.cut {
                    Block {
                        cut: below.cut,
                        ..now
                    }
                } else {
                    now
                };
            }
        }
        self.base = Some(base);
        self.lay_outlines();
    }

    pub fn get(&self, x: i32, z: i32) -> Option<Block> {
        let side = self.side as i32;
        (x >= 0 && z >= 0 && x < side && z < side).then(|| self.columns[(z * side + x) as usize])
    }

    /// The block at (`x`, `z`), clamped to the edge.
    pub fn at(&self, x: i32, z: i32) -> Block {
        let side = self.side as i32 - 1;
        self.columns[(z.clamp(0, side) * self.side as i32 + x.clamp(0, side)) as usize]
    }

    pub fn set(&mut self, x: i32, z: i32, block: Block) {
        let side = self.side as i32;
        if x >= 0 && z >= 0 && x < side && z < side {
            self.columns[(z * side + x) as usize] = block;
        }
    }

    /// The block under world (`wx`, `wz`).
    pub fn column_at(&self, wx: f32, wz: f32) -> (i32, i32) {
        let halo = MAP_HALO as f32;
        ((wx + halo).floor() as i32, (wz + halo).floor() as i32)
    }

    /// The level and kind the cut triangle of block (`x`, `z`) takes: its two neighbours
    /// across the cut corner, the lower of them (the one along x when they are as low).
    fn cut_fill(&self, x: i32, z: i32, cut: Cut) -> Block {
        let (cx, cz) = cut.corner().unwrap_or((0, 0));
        let a = self.at(x + cx, z);
        let b = self.at(x, z + cz);
        let fill = if a.depth() <= b.depth() { a } else { b };
        Block {
            cut: Cut::None,
            ..fill
        }
    }

    /// The effective block at a point (`u`, `v`) within block (`x`, `z`): itself, or what
    /// its cut triangle takes.
    pub fn sample(&self, x: i32, z: i32, u: f32, v: f32) -> Block {
        let block = self.at(x, z);
        if block.cut.removes(u, v) {
            self.cut_fill(x, z, block.cut)
        } else {
            block
        }
    }

    fn made(&self) -> Made {
        Made {
            planes: self.ramp_planes(),
            slopes: self.slopes(),
            ramps: self.ramp_ground(),
            water: self.free_water(),
        }
    }

    /// The cell whose block the point (`u`, `v`) within block (`x`, `z`) takes: itself, or
    /// the neighbour its cut triangle takes (as [`Blocks::sample`]), clamped to the grid.
    fn source(&self, x: i32, z: i32, u: f32, v: f32) -> (i32, i32) {
        let last = self.side as i32 - 1;
        let (x, z) = (x.clamp(0, last), z.clamp(0, last));
        let block = self.at(x, z);
        if !block.cut.removes(u, v) {
            return (x, z);
        }
        let (cx, cz) = block.cut.corner().unwrap_or((0, 0));
        let a = self.at(x + cx, z);
        let b = self.at(x, z + cz);
        if a.depth() <= b.depth() {
            ((x + cx).clamp(0, last), z)
        } else {
            (x, (z + cz).clamp(0, last))
        }
    }

    /// A lake's or a river's own surface and bed at vertex (`vx`, `vz`) for the water the
    /// point (`u`, `v`) of block (`x`, `z`) holds (D191), if it holds such water.
    #[allow(clippy::too_many_arguments)]
    fn free(
        &self,
        made: &Made,
        x: i32,
        z: i32,
        u: f32,
        v: f32,
        vx: i32,
        vz: i32,
    ) -> Option<(f32, f32)> {
        let free = made.water.as_ref()?;
        let (sx, sz) = self.source(x, z, u, v);
        let cell = (sz as u32) * self.side + sx as u32;
        let n = self.side as i32 + 1;
        let (vx, vz) = (vx.clamp(0, n - 1), vz.clamp(0, n - 1));
        free.at(cell, (vz * n + vx) as u32)
    }

    /// Every block's ramp plane (`None` off ramps): connected ramp blocks of one level and
    /// one direction share a plane that falls one level across them. A ramp left to find
    /// its own way down falls towards its lowest side, alone.
    pub fn ramp_planes(&self) -> Vec<Option<RampPlane>> {
        let side = self.side as i32;
        let mut planes = vec![None; self.columns.len()];
        let mut seen = vec![false; self.columns.len()];
        for start in 0..self.columns.len() {
            let first = self.columns[start];
            if first.kind != BlockKind::Ramp || seen[start] {
                continue;
            }
            // The region: this block alone when it finds its own way, otherwise every
            // ramp block joined to it at its level and direction.
            let mut region = vec![start];
            seen[start] = true;
            if first.ramp != 0 {
                let mut k = 0;
                while k < region.len() {
                    let i = region[k] as i32;
                    let (x, z) = (i % side, i / side);
                    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        let (nx, nz) = (x + dx, z + dz);
                        if nx < 0 || nz < 0 || nx >= side || nz >= side {
                            continue;
                        }
                        let j = (nz * side + nx) as usize;
                        let n = self.columns[j];
                        if !seen[j]
                            && n.kind == BlockKind::Ramp
                            && n.level == first.level
                            && n.ramp == first.ramp
                        {
                            seen[j] = true;
                            region.push(j);
                        }
                    }
                    k += 1;
                }
            }
            let dir = if first.ramp != 0 {
                let (dx, dz) = RAMP_DIRECTIONS[(first.ramp - 1) as usize];
                let l = ((dx * dx + dz * dz) as f32).sqrt();
                [dx as f32 / l, dz as f32 / l]
            } else {
                let i = start as i32;
                let (dx, dz) = self.ramp_down(i % side, i / side);
                [dx as f32, dz as f32]
            };
            // The plane spans the region's ramp ground along its direction: every block's
            // corners but a cut one.
            let (mut s0, mut s1) = (f32::MAX, f32::MIN);
            for &i in &region {
                let (x, z) = ((i as i32 % side) as f32, (i as i32 / side) as f32);
                let cut = self.columns[i].cut.corner();
                for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                    if cut.is_some_and(|(cx, cz)| (cx > 0) == (u > 0.5) && (cz > 0) == (v > 0.5)) {
                        continue;
                    }
                    let s = (x + u) * dir[0] + (z + v) * dir[1];
                    s0 = s0.min(s);
                    s1 = s1.max(s);
                }
            }
            let plane = RampPlane { dir, s0, s1 };
            for &i in &region {
                planes[i] = Some(plane);
            }
        }
        planes
    }

    /// A ramp block's height at (`u`, `v`) within it, on its plane.
    pub fn ramp_height(&self, planes: &[Option<RampPlane>], x: i32, z: i32, u: f32, v: f32) -> f32 {
        let block = self.at(x, z);
        let top = BASE_HEIGHT + block.level as f32 * LEVEL_HEIGHT;
        let side = self.side as i32 - 1;
        let (cx, cz) = (x.clamp(0, side), z.clamp(0, side));
        let Some(plane) = planes[(cz * self.side as i32 + cx) as usize] else {
            return top;
        };
        top - plane.fall(cx as f32 + u, cz as f32 + v) * LEVEL_HEIGHT
    }

    /// For a ramp block: the direction (dx, dz) towards its lower side, the lowest
    /// neighbour among the four, preferring the one opposite a neighbour at its own level.
    pub fn ramp_down(&self, x: i32, z: i32) -> (i32, i32) {
        let level = self.at(x, z).level;
        let mut best = (0, 1);
        let mut score = i32::MIN;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let down = self.at(x + dx, z + dz);
            let up = self.at(x - dx, z - dz);
            let drop = level as i32 - down.level as i32;
            let mut s = if drop == 1 { 10 } else { -10 * drop.abs() };
            if up.level >= level && up.kind != BlockKind::Ramp {
                s += 5;
            }
            if down.kind.closed() {
                s -= 20;
            }
            if s > score {
                score = s;
                best = (dx, dz);
            }
        }
        best
    }

    /// The surface height block (`x`, `z`) makes at its corner (`u`, `v`) (ground, bed
    /// under water). (`su`, `sv`) is the same point nudged inside the block, which decides
    /// the cut.
    #[allow(clippy::too_many_arguments)]
    fn surface(&self, made: &Made, x: i32, z: i32, su: f32, sv: f32, u: f32, v: f32) -> f32 {
        let block = self.sample(x, z, su, sv);
        let top = BASE_HEIGHT + block.level as f32 * LEVEL_HEIGHT;
        if block.kind.water()
            && let Some((_, bed)) = self.free(made, x, z, su, sv, x + u as i32, z + v as i32)
        {
            return bed;
        }
        match block.kind {
            BlockKind::Ramp => self.ramp_height(&made.planes, x, z, u, v),
            BlockKind::Slope => made
                .slopes
                .as_ref()
                .and_then(|s| s.at(x + u.round() as i32, z + v.round() as i32))
                .unwrap_or(top),
            BlockKind::Shallow => top - WATER_BELOW - SHALLOW_DEPTH,
            BlockKind::Deep => top - DEEP_BED,
            BlockKind::Ice => top - 0.15,
            BlockKind::Void => VOID_HEIGHT,
            _ => top,
        }
    }

    /// The water surface over a water block at its corner (`vx`, `vz`), if it is one: a
    /// lake's or a river's own (D191), else a quarter level under its level (D141).
    #[allow(clippy::too_many_arguments)]
    fn water(&self, made: &Made, x: i32, z: i32, u: f32, v: f32, vx: i32, vz: i32) -> Option<f32> {
        let block = self.sample(x, z, u, v);
        let top = BASE_HEIGHT + block.level as f32 * LEVEL_HEIGHT;
        match block.kind {
            BlockKind::Shallow | BlockKind::Deep => Some(
                self.free(made, x, z, u, v, vx, vz)
                    .map_or(top - WATER_BELOW, |(surface, _)| surface),
            ),
            _ => None,
        }
    }

    /// A map's terrain made of these blocks (`size` cells per side): its heights, water and
    /// closed cells, still water, and no painted ground (its biome generates that).
    pub fn terrain(&self, size: u32) -> TerrainData {
        let span = size + 2 * MAP_HALO;
        let vertices = (span + 1) as usize;
        let floats = |v: f32| Grid(v.to_le_bytes().repeat(vertices * vertices));
        let mut terrain = TerrainData {
            version: crate::map::Version,
            size,
            texture_grid: None,
            heights: floats(0.0),
            water_heights: floats(DRY_WATER_HEIGHT as f32),
            water_flow: Grid([128, 128, 0, 0].repeat((span * span) as usize)),
            water_profiles: Vec::new(),
            grass: floats(0.0),
            rock: floats(0.0),
            paint: Vec::new(),
            shade: None,
            blocked: None,
            overlay: None,
            blocks: None,
            weights: None,
            walls: None,
            grass_cover: None,
            shape: None,
            ramps: Vec::new(),
            outlines: Vec::new(),
            curves: Default::default(),
            blocks_base: None,
        };
        self.apply(&mut terrain);
        terrain
    }

    /// Writes the heights, water surfaces and closed cells the blocks make into `terrain`.
    /// A vertex takes the highest surface of the four blocks round it, so a raised block
    /// keeps its whole top and its cliff falls within the lower neighbour's first cell.
    pub fn apply(&self, terrain: &mut TerrainData) {
        let vertices = terrain.vertices();
        let span = terrain.span();
        let mut heights = Vec::with_capacity((vertices * vertices * 4) as usize);
        let mut water = Vec::with_capacity((vertices * vertices * 4) as usize);
        let made = self.made();
        for vz in 0..vertices as i32 {
            for vx in 0..vertices as i32 {
                let (h, surface) = self.vertex(&made, vx, vz);
                heights.extend_from_slice(&h.to_le_bytes());
                water.extend_from_slice(&surface.to_le_bytes());
            }
        }
        let mut blocked = vec![0u8; (span * span) as usize];
        for cz in 0..span as i32 {
            for cx in 0..span as i32 {
                if self.closed(cx, cz) {
                    blocked[(cz as u32 * span + cx as u32) as usize] = 1;
                }
            }
        }
        terrain.heights = Grid(heights);
        terrain.water_heights = Grid(water);
        terrain.blocked = Some(Grid(blocked));
        terrain.blocks = Some(self.encode());
        terrain.shape = self.shape_normalised().map(|s| super::shape::encode(&s));
        terrain.ramps = self.ramps.clone();
        // The rivers' flow (D191); a map without rivers keeps the flow it has.
        if let Some(rivers) = made.water.as_ref().map(|w| &w.rivers)
            && !self.curves.rivers.is_empty()
        {
            terrain.water_flow = Grid(super::curves::flow_grid(
                rivers,
                self.side,
                &terrain.water_flow.0,
            ));
        }
        self.store_outlines(terrain);
    }

    /// The outlines, the curves and the base layer under them, as the terrain keeps them.
    fn store_outlines(&self, terrain: &mut TerrainData) {
        terrain.outlines = self.outlines.clone();
        terrain.curves = self.curves.clone();
        terrain.blocks_base = self
            .base
            .as_ref()
            .filter(|_| self.has_layers())
            .map(|b| encode_columns(b));
    }

    /// Like [`Blocks::apply`] on `terrain` that holds what `before` applied, writing only
    /// around the blocks that differ (a brush stroke on a large map): the same bytes as
    /// the whole apply. A `terrain` that does not match `before`'s shape is applied whole.
    pub fn apply_changed(&self, before: &Blocks, terrain: &mut TerrainData) {
        let vertices = terrain.vertices();
        let span = terrain.span();
        let samples = (vertices * vertices * 4) as usize;
        let fits = before.side == self.side
            && self.side == span
            && before.columns.len() == self.columns.len()
            && terrain.heights.0.len() == samples
            && terrain.water_heights.0.len() == samples
            && terrain
                .blocked
                .as_ref()
                .is_some_and(|g| g.0.len() == (span * span) as usize);
        if !fits {
            return self.apply(terrain);
        }
        let made = self.made();
        let old = before.made();
        let (planes, old_planes) = (&made.planes, &old.planes);
        let side = self.side as i32;
        let mut changed: Option<(i32, i32, i32, i32)> = None;
        let mut grow = |x: i32, z: i32| {
            changed = Some(match changed {
                Some((x0, z0, x1, z1)) => (x0.min(x), z0.min(z), x1.max(x), z1.max(z)),
                None => (x, z, x, z),
            });
        };
        // The blocks that differ: their block or ramp plane.
        for z in 0..side {
            for x in 0..side {
                let i = (z * side + x) as usize;
                if self.columns[i] != before.columns[i] || planes[i] != old_planes[i] {
                    grow(x, z);
                }
            }
        }
        let n = vertices as usize;
        // The vertex `i` stands at a corner of the blocks up to it.
        let block_of = |i: usize| {
            (
                ((i % n) as i32).min(side - 1),
                ((i / n) as i32).min(side - 1),
            )
        };
        // The blocks whose slope surface differs (a slope's whole region follows a stroke
        // at its edge).
        if made.slopes.is_some() || old.slopes.is_some() {
            let at = |s: &Option<super::slope::Slopes>, i: usize| {
                s.as_ref().map_or(f32::NEG_INFINITY, |s| s.heights[i])
            };
            for i in 0..n * n {
                if at(&made.slopes, i) != at(&old.slopes, i) {
                    let (x, z) = block_of(i);
                    grow(x, z);
                }
            }
        }
        // The blocks whose placed ramps' ground differs (D160).
        if made.ramps.is_some() || old.ramps.is_some() {
            let at = |g: &Option<super::ramp::Ground>, i: usize| {
                g.as_ref()
                    .map_or((f32::NEG_INFINITY, false), |g| (g.heights[i], g.replace[i]))
            };
            let cells =
                |g: &Option<super::ramp::Ground>, i: usize| g.as_ref().map_or(0, |g| g.cells[i]);
            let span = span as usize;
            for i in 0..n * n {
                let cell = i % n < span && i / n < span && {
                    let c = (i / n) * span + i % n;
                    cells(&made.ramps, c) != cells(&old.ramps, c)
                };
                if cell || at(&made.ramps, i) != at(&old.ramps, i) {
                    let (x, z) = block_of(i);
                    grow(x, z);
                }
            }
        }
        // The cells and vertices whose lakes' or rivers' own water differs (D191).
        if made.water != old.water {
            let s = side as u32;
            for w in [&made.water, &old.water].into_iter().flatten() {
                for &c in w.lake_cells.keys().chain(w.rivers.cells.keys()) {
                    grow((c % s) as i32, (c / s) as i32);
                }
                for &v in w.rivers.vertices.keys() {
                    let (x, z) = block_of(v as usize);
                    grow(x, z);
                }
            }
        }
        if let Some((x0, z0, x1, z1)) = changed {
            // A cut block takes its fill from its neighbours: theirs follow too.
            let (x0, z0) = ((x0 - 1).max(0), (z0 - 1).max(0));
            let (x1, z1) = ((x1 + 1).min(side - 1), (z1 + 1).min(side - 1));
            // Every vertex touching those blocks, and every cell they are.
            let last = vertices as i32 - 1;
            for vz in z0..=(z1 + 1).min(last) {
                for vx in x0..=(x1 + 1).min(last) {
                    let (h, surface) = self.vertex(&made, vx, vz);
                    let at = (vz as usize * vertices as usize + vx as usize) * 4;
                    terrain.heights.0[at..at + 4].copy_from_slice(&h.to_le_bytes());
                    terrain.water_heights.0[at..at + 4].copy_from_slice(&surface.to_le_bytes());
                }
            }
            if let Some(blocked) = &mut terrain.blocked {
                for cz in z0..=z1 {
                    for cx in x0..=x1 {
                        blocked.0[(cz as u32 * span + cx as u32) as usize] =
                            u8::from(self.closed(cx, cz));
                    }
                }
            }
        }
        terrain.blocks = Some(self.encode());
        terrain.shape = self.shape_normalised().map(|s| super::shape::encode(&s));
        terrain.ramps = self.ramps.clone();
        // The rivers' flow (D191): made again while there are rivers or were.
        if !self.curves.rivers.is_empty() || !before.curves.rivers.is_empty() {
            let carved = made.water.map(|w| w.rivers).unwrap_or_default();
            terrain.water_flow = Grid(super::curves::flow_grid(
                &carved,
                self.side,
                &terrain.water_flow.0,
            ));
        }
        self.store_outlines(terrain);
    }

    /// The height and water surface of vertex (`vx`, `vz`): the highest surface of the
    /// blocks round it, and the highest water over them.
    fn vertex(&self, made: &Made, vx: i32, vz: i32) -> (f32, f32) {
        let round = round_vertex(vx, vz);
        let mut h = f32::MIN;
        let mut w: Option<f32> = None;
        for &(x, z, u, v) in &round {
            let (su, sv) = (inside(u), inside(v));
            h = h.max(self.surface(made, x, z, su, sv, u, v));
            if let Some(level) = self.water(made, x, z, su, sv, vx, vz) {
                w = Some(w.map_or(level, |o: f32| o.max(level)));
            }
        }
        // A vertex shared with dry ground keeps the dry bank's height under water
        // only where every block round it is water.
        let all_water = round
            .iter()
            .all(|&(x, z, u, v)| self.sample(x, z, inside(u), inside(v)).kind.water());
        if all_water {
            h = round
                .iter()
                .map(|&(x, z, u, v)| self.surface(made, x, z, inside(u), inside(v), u, v))
                .fold(f32::MAX, f32::min);
        } else if let Some(ground) = &made.ramps {
            // A placed ramp's ground (D160): its middle in place of the blocks', its spill
            // over them.
            h = ground.over(vx, vz, h);
        }
        (h, w.unwrap_or(DRY_WATER_HEIGHT as f32))
    }

    /// The kind of block (`x`, `z`) for play: its own (its middle never lies in its cut).
    pub fn kind(&self, x: i32, z: i32) -> BlockKind {
        self.at(x, z).kind
    }

    /// Whether cell (`cx`, `cz`) is closed.
    fn closed(&self, cx: i32, cz: i32) -> bool {
        self.kind(cx, cz).closed()
    }

    /// Whether any block is a void.
    pub fn has_void(&self) -> bool {
        self.columns.iter().any(|b| b.kind == BlockKind::Void)
    }

    /// Where the voids lie among the terrain's vertices and the ledges they fall from,
    /// for the ground `heights` (one per vertex, `vertices²`, row index z: the map's own
    /// or the generator's); `None` without a void.
    pub fn abyss(&self, heights: &[f32]) -> Option<Abyss> {
        if !self.has_void() {
            return None;
        }
        let _span = tracing::info_span!("blocks_abyss").entered();
        let side = (self.side + 1) as usize;
        if heights.len() != side * side {
            return None;
        }
        let mut state = vec![0u8; side * side];
        for vz in 0..side as i32 {
            for vx in 0..side as i32 {
                let void = round_vertex(vx, vz)
                    .iter()
                    .filter(|&&(x, z, u, v)| {
                        self.sample(x, z, inside(u), inside(v)).kind == BlockKind::Void
                    })
                    .count();
                state[vz as usize * side + vx as usize] = match void {
                    0 => Abyss::OUTSIDE,
                    4 => Abyss::INSIDE,
                    _ => Abyss::EDGE,
                };
            }
        }
        // A diagonal cut leaves ground vertices next to inside ones with no block boundary
        // between them: they are the ledge's edge too.
        let inside_state = state.clone();
        for z in 0..side {
            for x in 0..side {
                let i = z * side + x;
                if state[i] != Abyss::OUTSIDE {
                    continue;
                }
                let near = (z.saturating_sub(1)..=(z + 1).min(side - 1)).any(|nz| {
                    (x.saturating_sub(1)..=(x + 1).min(side - 1))
                        .any(|nx| inside_state[nz * side + nx] == Abyss::INSIDE)
                });
                if near {
                    state[i] = Abyss::EDGE;
                }
            }
        }
        // Inside, the rim of the nearest edge: a breadth-first walk out from every edge
        // vertex at once, in index order (deterministic).
        let mut rim = heights.to_vec();
        let mut reached: Vec<bool> = state.iter().map(|&s| s != Abyss::INSIDE).collect();
        let mut queue: std::collections::VecDeque<usize> = (0..side * side)
            .filter(|&i| state[i] == Abyss::EDGE)
            .collect();
        while let Some(i) = queue.pop_front() {
            let (x, z) = (i % side, i / side);
            for (dx, dz) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let (nx, nz) = (x as i32 + dx, z as i32 + dz);
                if nx < 0 || nz < 0 || nx >= side as i32 || nz >= side as i32 {
                    continue;
                }
                let j = nz as usize * side + nx as usize;
                if !reached[j] {
                    reached[j] = true;
                    rim[j] = rim[i];
                    queue.push_back(j);
                }
            }
        }
        for (r, &seen) in rim.iter_mut().zip(&reached) {
            if !seen {
                *r = VOID_HEIGHT;
            }
        }
        // Near a higher ledge, its rim: every face falling into the void, whichever ledge
        // it hangs from, sinks into the abyss from its own top (a separable maximum over
        // [`ABYSS_REACH`] vertices each way, inside the void only).
        let reach = ABYSS_REACH as i32;
        for axis in 0..2 {
            let before = rim.clone();
            for z in 0..side as i32 {
                for x in 0..side as i32 {
                    let i = z as usize * side + x as usize;
                    if state[i] != Abyss::INSIDE {
                        continue;
                    }
                    for k in -reach..=reach {
                        let (nx, nz) = if axis == 0 { (x + k, z) } else { (x, z + k) };
                        if nx < 0 || nz < 0 || nx >= side as i32 || nz >= side as i32 {
                            continue;
                        }
                        let j = nz as usize * side + nx as usize;
                        if state[j] != Abyss::OUTSIDE {
                            rim[i] = rim[i].max(before[j]);
                        }
                    }
                }
            }
        }
        Some(Abyss {
            vertices: side,
            rim,
            state,
        })
    }
}

/// Blocks as `blocks.grid` stores them: 4 bytes each.
pub fn encode_columns(columns: &[Block]) -> Grid {
    Grid(
        columns
            .iter()
            .flat_map(|b| [b.level, b.kind as u8, b.cut as u8 | (b.ramp << 4), b.style])
            .collect(),
    )
}

/// How far (vertices, metres) a ledge's rim reaches over a void past the nearest one: about
/// as far as a face falling into it reaches out.
pub const ABYSS_REACH: usize = 4;

/// The voids of a map's blocks among its terrain's vertices ([`Blocks::abyss`]): which
/// vertices lie inside one, on its edge (the ledge's last vertices) or outside, and the
/// height of the ledge each falls from.
#[derive(Debug, Clone, PartialEq)]
pub struct Abyss {
    /// Vertices per side (row index z, from the halo's corner).
    pub vertices: usize,
    /// The ledge's height: a vertex's own ground off the voids' inside, the nearest
    /// edge's within.
    pub rim: Vec<f32>,
    /// [`Abyss::OUTSIDE`], [`Abyss::EDGE`] or [`Abyss::INSIDE`] per vertex.
    pub state: Vec<u8>,
}

impl Abyss {
    pub const OUTSIDE: u8 = 0;
    /// Between a void and the ground beside it: the ledge's last vertex.
    pub const EDGE: u8 = 1;
    /// Every block round it is void.
    pub const INSIDE: u8 = 2;

    /// Whether vertex `i` touches a void.
    pub fn void(&self, i: usize) -> bool {
        self.state[i] != Self::OUTSIDE
    }

    /// The bilinear rim and share of void at a point `x`, `z` in vertex units from vertex
    /// 0: what a surface over the void falls from.
    pub fn at(&self, x: f32, z: f32) -> (f32, f32) {
        let last = (self.vertices - 1) as f32;
        let (x, z) = (x.clamp(0.0, last), z.clamp(0.0, last));
        let (x0, z0) = (x.floor() as usize, z.floor() as usize);
        let (x1, z1) = (
            (x0 + 1).min(self.vertices - 1),
            (z0 + 1).min(self.vertices - 1),
        );
        let (fx, fz) = (x - x0 as f32, z - z0 as f32);
        let mut rim = 0.0;
        let mut share = 0.0;
        for (vx, vz, w) in [
            (x0, z0, (1.0 - fx) * (1.0 - fz)),
            (x1, z0, fx * (1.0 - fz)),
            (x0, z1, (1.0 - fx) * fz),
            (x1, z1, fx * fz),
        ] {
            let i = vz * self.vertices + vx;
            rim += self.rim[i] * w;
            share += f32::from(u8::from(self.void(i))) * w;
        }
        (rim, share)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terrain(size: u32) -> TerrainData {
        let span = size + 2 * MAP_HALO;
        let vertices = (span + 1) as usize;
        let floats = |v: f32| Grid(v.to_le_bytes().repeat(vertices * vertices));
        TerrainData {
            version: crate::map::Version,
            size,
            texture_grid: None,
            heights: floats(0.0),
            water_heights: floats(DRY_WATER_HEIGHT as f32),
            water_flow: Grid([128, 128, 0, 0].repeat((span * span) as usize)),
            water_profiles: Vec::new(),
            grass: floats(0.0),
            rock: floats(0.0),
            paint: Vec::new(),
            shade: None,
            blocked: None,
            overlay: None,
            blocks: None,
            weights: None,
            walls: None,
            grass_cover: None,
            shape: None,
            ramps: Vec::new(),
            outlines: Vec::new(),
            curves: Default::default(),
            blocks_base: None,
        }
    }

    fn height(t: &TerrainData, x: u32, z: u32) -> f32 {
        let i = ((z + MAP_HALO) * t.vertices() + x + MAP_HALO) as usize * 4;
        f32::from_le_bytes(t.heights.0[i..i + 4].try_into().unwrap())
    }

    /// Sets the blocks of world cells `x0..x1` × `z0..z1` (`MAP_HALO` added).
    fn fill(blocks: &mut Blocks, (x0, x1): (i32, i32), (z0, z1): (i32, i32), block: Block) {
        let h = MAP_HALO as i32;
        for z in z0..z1 {
            for x in x0..x1 {
                blocks.set(x + h, z + h, block);
            }
        }
    }

    #[test]
    fn a_raised_block_keeps_its_top_and_falls_as_a_cliff() {
        let mut t = terrain(256);
        let mut blocks = Blocks::flat(256);
        fill(&mut blocks, (100, 104), (100, 104), Block::ground(2));
        blocks.apply(&mut t);
        // The blocks span cells 100–104 (their vertices included) at level 2.
        let top = BASE_HEIGHT + 2.0 * LEVEL_HEIGHT;
        let below = BASE_HEIGHT + LEVEL_HEIGHT;
        assert_eq!(height(&t, 100, 100), top);
        assert_eq!(height(&t, 104, 102), top);
        assert_eq!(height(&t, 105, 102), below);
        assert_eq!(height(&t, 99, 102), below);
    }

    #[test]
    fn a_ramp_climbs_one_level_across_its_blocks_gently_enough_to_walk() {
        let mut t = terrain(256);
        let mut blocks = Blocks::flat(256);
        // A plateau at level 2 to the west, four cells of ramp, the plain (level 1) east.
        fill(&mut blocks, (88, 100), (92, 112), Block::ground(2));
        let ramp = Block {
            level: 2,
            kind: BlockKind::Ramp,
            ramp: ramp_direction(1.0, 0.0),
            ..Block::default()
        };
        fill(&mut blocks, (100, 104), (92, 112), ramp);
        blocks.apply(&mut t);
        let mut previous = height(&t, 100, 102);
        for cx in 101..=104 {
            let h = height(&t, cx, 102);
            assert!(
                previous - h <= 0.9,
                "a step of {} m is a cliff",
                previous - h
            );
            previous = h;
        }
        assert_eq!(height(&t, 104, 102), BASE_HEIGHT + LEVEL_HEIGHT);
    }

    #[test]
    fn closed_kinds_close_their_cells_and_a_cut_gives_its_corner_away() {
        let mut t = terrain(256);
        let mut blocks = Blocks::flat(256);
        let h = MAP_HALO as i32;
        blocks.set(
            100 + h,
            100 + h,
            Block {
                level: 2,
                kind: BlockKind::Wall,
                cut: Cut::SouthEast,
                ..Block::default()
            },
        );
        blocks.apply(&mut t);
        let span = t.span();
        let closed = |cx: u32, cz: u32| {
            t.blocked.as_ref().unwrap().0[((cz + MAP_HALO) * span + cx + MAP_HALO) as usize] != 0
        };
        assert!(closed(100, 100), "the cut block is closed");
        assert!(!closed(101, 100) && !closed(100, 101));
        let (top, below) = (BASE_HEIGHT + 2.0 * LEVEL_HEIGHT, BASE_HEIGHT + LEVEL_HEIGHT);
        assert_eq!(height(&t, 100, 100), top);
        // Its diagonal keeps the block's top, the cut corner the ground beside it.
        assert_eq!(height(&t, 101, 100), top);
        assert_eq!(height(&t, 100, 101), top);
        assert_eq!(height(&t, 101, 101), below);
    }

    #[test]
    fn a_diagonal_ramp_region_falls_as_one_walkable_plane() {
        let mut t = terrain(256);
        let mut blocks = Blocks::flat(256);
        // A plateau (level 2) north-west of a band of ramps running south-west to
        // north-east, falling south-east to the plain.
        for z in 40..200 {
            for x in 40..200 {
                let d = x + z;
                if d < 232 {
                    blocks.set(x, z, Block::ground(2));
                } else if d < 248 {
                    blocks.set(
                        x,
                        z,
                        Block {
                            level: 2,
                            kind: BlockKind::Ramp,
                            ramp: ramp_direction(1.0, 1.0),
                            ..Block::default()
                        },
                    );
                }
            }
        }
        blocks.apply(&mut t);
        // Along the diagonal through the band's middle, from plateau to plain.
        let at = |k: u32| height(&t, k - MAP_HALO, k - MAP_HALO);
        let (top, foot) = (at(100), at(140));
        assert_eq!(top, BASE_HEIGHT + 2.0 * LEVEL_HEIGHT);
        assert_eq!(foot, BASE_HEIGHT + LEVEL_HEIGHT);
        for k in 100..140 {
            let step = at(k) - at(k + 1);
            assert!((-0.01..=0.9).contains(&step), "a step of {step} m at {k}");
        }
        // Across the band the plane is level: the same fall at two points on one line.
        assert_eq!(height(&t, 110, 130), height(&t, 130, 110));
    }

    #[test]
    fn blocks_survive_their_grid() {
        let mut blocks = Blocks::flat(256);
        blocks.set(
            3,
            4,
            Block {
                level: 5,
                kind: BlockKind::Shallow,
                cut: Cut::NorthEast,
                ramp: 3,
                style: 2,
            },
        );
        assert_eq!(Blocks::decode(&blocks.encode(), 256).unwrap(), blocks);
        // The top level and the void survive too.
        blocks.set(5, 6, Block::ground(MAX_LEVEL));
        blocks.set(
            7,
            6,
            Block {
                kind: BlockKind::Void,
                ..Block::default()
            },
        );
        assert_eq!(Blocks::decode(&blocks.encode(), 256).unwrap(), blocks);
    }

    /// A void between two ledges: closed, low for the simulation, the ledges keeping their
    /// whole tops; the abyss finds its inside and the rim each part falls from.
    #[test]
    fn a_void_is_closed_low_ground_whose_ledges_keep_their_tops() {
        let mut t = terrain(256);
        let mut blocks = Blocks::flat(256);
        // Level 15 to the west, level 2 to the east, twelve cells of void between.
        let void = Block {
            level: 9,
            kind: BlockKind::Void,
            ..Block::default()
        };
        fill(&mut blocks, (76, 96), (84, 120), Block::ground(MAX_LEVEL));
        fill(&mut blocks, (96, 108), (84, 120), void);
        fill(&mut blocks, (108, 128), (84, 120), Block::ground(2));
        // A ledge corner cut at 45° into the void.
        let h = MAP_HALO as i32;
        blocks.set(
            108 + h,
            120 + h,
            Block {
                level: 2,
                cut: Cut::NorthWest,
                ..Block::default()
            },
        );
        blocks.set(
            107 + h,
            120 + h,
            Block {
                kind: BlockKind::Void,
                ..Block::default()
            },
        );
        blocks.apply(&mut t);
        let top = BASE_HEIGHT + f32::from(MAX_LEVEL) * LEVEL_HEIGHT;
        assert_eq!(height(&t, 96, 100), top, "the high ledge keeps its edge");
        assert_eq!(height(&t, 102, 100), VOID_HEIGHT);
        assert_eq!(height(&t, 108, 100), BASE_HEIGHT + 2.0 * LEVEL_HEIGHT);
        let span = t.span();
        let closed = |cx: u32, cz: u32| {
            t.blocked.as_ref().unwrap().0[((cz + MAP_HALO) * span + cx + MAP_HALO) as usize] != 0
        };
        assert!(closed(97, 100) && closed(107, 100));
        assert!(!closed(95, 100) && !closed(108, 100));
        let heights: Vec<f32> = t
            .heights
            .0
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let abyss = blocks.abyss(&heights).expect("a void");
        let v = |cx: u32| ((100 + MAP_HALO) * t.vertices() + cx + MAP_HALO) as usize;
        assert_eq!(abyss.state[v(95)], Abyss::OUTSIDE);
        assert_eq!(abyss.state[v(96)], Abyss::EDGE);
        assert_eq!(abyss.state[v(97)], Abyss::INSIDE);
        assert_eq!(abyss.rim[v(97)], top, "beside the high ledge, its rim");
        assert_eq!(abyss.rim[v(107)], BASE_HEIGHT + 2.0 * LEVEL_HEIGHT);
        // The edge always lies between ground and the void's inside, along a cut too.
        let side = abyss.vertices;
        for i in 0..side * side {
            if abyss.state[i] == Abyss::OUTSIDE {
                let (x, z) = (i % side, i / side);
                for nz in z.saturating_sub(1)..=(z + 1).min(side - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(side - 1) {
                        assert_ne!(abyss.state[nz * side + nx], Abyss::INSIDE, "at {x}, {z}");
                    }
                }
            }
        }
        assert!(Blocks::flat(256).abyss(&heights).is_none());
    }

    /// Strokes of every kind, cut and ramp, one after another: applying only what changed
    /// gives the same bytes as applying the whole map.
    #[test]
    fn applying_what_changed_matches_the_whole_apply() {
        let mut seed = 0x9e37_79b9_u32;
        let mut next = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let kinds = BlockKind::ALL;
        let mut blocks = Blocks::flat(128);
        let mut whole = terrain(128);
        blocks.apply(&mut whole);
        let mut changed = whole.clone();
        let side = blocks.side;
        for stroke in 0..120 {
            let before = blocks.clone();
            let (x, z) = (next(side) as i32, next(side) as i32);
            let (w, h) = (1 + next(12) as i32, 1 + next(12) as i32);
            for dz in 0..h {
                for dx in 0..w {
                    // Whole areas of one block, and some cells of their own.
                    let block = Block {
                        level: next(16) as u8,
                        kind: kinds[next(9) as usize],
                        cut: Cut::from_u8(next(5) as u8),
                        ramp: next(9) as u8,
                        style: next(3) as u8,
                    };
                    if stroke % 3 == 0 || (dx == 0 && dz == 0) {
                        blocks.set(x + dx, z + dz, block);
                    } else {
                        let first = blocks.at(x, z);
                        blocks.set(x + dx, z + dz, first);
                    }
                }
            }
            blocks.apply_changed(&before, &mut changed);
            blocks.apply(&mut whole);
            assert!(
                changed.heights == whole.heights,
                "heights after stroke {stroke}"
            );
            assert!(
                changed.water_heights == whole.water_heights,
                "water after {stroke}"
            );
            assert!(
                changed.blocked == whole.blocked,
                "closed cells after {stroke}"
            );
            assert!(changed.blocks == whole.blocks);
        }
    }
}
