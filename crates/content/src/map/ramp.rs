//! Ramps (D160): a ramp is one object of the map, stored in `terrain/ramps.json`: where it
//! meets a cliff's edge, the way it falls (straight out from that edge), its width and
//! length in cells, how much of it is cut into the plateau and whether its edges are
//! straight or natural. The ground is made from it as cliffs are made from blocks: the
//! blocks under it stay the plateau and the ground as painted, so changing a ramp makes
//! its ground again, and removing it leaves the cliff exactly as it was.
//!
//! - **Its frame**: `s` runs down its fall from the cliff's edge (0 there, negative into
//!   the plateau), `t` across it, both in cells. A step of its size is a cell along an
//!   axis and a cell's diagonal (1.41 m) along a diagonal, as the blocks' own diagonal
//!   edges run.
//! - **The middle**: a plane `width` steps across from the plateau's level at
//!   `s = −cut` down to the ground's at its foot, `s = length − cut`. Whatever of it lies
//!   behind the edge is cut into the plateau, in a notch whose walls run down its sides;
//!   whatever lies before it stands on the lower ground.
//! - **Edges**: straight sides are walls, as the old ramps' (D140). Natural ones spill
//!   sand past the middle on both sides of the part before the cliff, no steeper than
//!   [`FLANK`] a cell; their foot is one line ([`FOOT`]): straight across the front, then a
//!   wide, flat arc back to the cliff, meeting it at a right angle, so no cell holds the
//!   plateau, the hill and the lower ground at once.
//! - **What it makes** ([`Blocks::ramp_ground`]): heights per terrain vertex (the
//!   middle replaces the blocks' ground, the spill only raises it) and a kind per cell for
//!   the generator (the middle a ramp's, the spill a hill's), so the walls, their rock and
//!   the ground behind them come out of the one decision every cliff goes through (D159).
//!   Plain `f32` arithmetic with `sqrt` only, in index order: the same on every platform,
//!   and stored in the map's heights as every ramp's are.
//! - **Its back** ([`Back`], ramps on outlines, D191): where the higher side's edge curves
//!   away behind the ramp's straight top (a convex curve), its ground runs back to that
//!   edge: the middle at the plateau's height, the spill at its height at the cliff, so no
//!   low ground is left between the curve and the ramp and the cliff ends where the ramp's
//!   ground reaches it.

use super::MAP_HALO;
use super::blocks::{BASE_HEIGHT, Block, BlockKind, Blocks, LEVEL_HEIGHT};
use super::slope::FLANK;
use serde::{Deserialize, Serialize};

/// The narrowest and shortest ramp, cells (steps along a diagonal).
pub const LEAST: u8 = 4;
/// The widest and longest ramp, cells.
pub const MOST: u8 = 64;
/// Cells of length a ramp needs per level it climbs: a level over eight cells falls
/// 37.5 cm a cell, gentler than any wall (the generator's `RAMP_STEP`) and than a climb
/// units cannot make, as a hill needs (`super::slope::SLOPE_CELLS_PER_LEVEL`).
pub const CELLS_PER_LEVEL: u8 = 8;

/// The way a ramp falls (downhill), north being `z = 0`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Fall {
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
    Nw,
}

impl Fall {
    /// Clockwise from north, as a compass shows them.
    pub const ALL: [Fall; 8] = [
        Fall::N,
        Fall::Ne,
        Fall::E,
        Fall::Se,
        Fall::S,
        Fall::Sw,
        Fall::W,
        Fall::Nw,
    ];

    /// The way it falls, a step on each axis.
    pub fn vector(self) -> (i32, i32) {
        match self {
            Fall::N => (0, -1),
            Fall::Ne => (1, -1),
            Fall::E => (1, 0),
            Fall::Se => (1, 1),
            Fall::S => (0, 1),
            Fall::Sw => (-1, 1),
            Fall::W => (-1, 0),
            Fall::Nw => (-1, -1),
        }
    }

    pub fn diagonal(self) -> bool {
        let (dx, dz) = self.vector();
        dx != 0 && dz != 0
    }

    /// The fall of a step (`dx`, `dz`), each −1, 0 or 1.
    pub fn of(dx: i32, dz: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.vector() == (dx, dz))
    }

    pub fn short(self) -> &'static str {
        match self {
            Fall::N => "n",
            Fall::Ne => "ne",
            Fall::E => "e",
            Fall::Se => "se",
            Fall::S => "s",
            Fall::Sw => "sw",
            Fall::W => "w",
            Fall::Nw => "nw",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Fall::N => "north",
            Fall::Ne => "north-east",
            Fall::E => "east",
            Fall::Se => "south-east",
            Fall::S => "south",
            Fall::Sw => "south-west",
            Fall::W => "west",
            Fall::Nw => "north-west",
        }
    }

    /// The fall named `name` (`se`, `south-east`, `southeast`).
    pub fn named(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase().replace([' ', '_'], "-");
        Self::ALL
            .into_iter()
            .find(|f| name == f.short() || name == f.name() || name == f.name().replace('-', ""))
    }
}

/// A ramp's sides.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Edges {
    /// Hard sides: walls, no spill.
    #[default]
    Straight,
    /// A hill: sand spilling past its middle on both sides.
    Natural,
}

impl Edges {
    pub fn name(self) -> &'static str {
        match self {
            Edges::Straight => "Straight",
            Edges::Natural => "Natural",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        [Edges::Straight, Edges::Natural]
            .into_iter()
            .find(|e| e.name().eq_ignore_ascii_case(name))
    }
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// One ramp, as the map stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ramp {
    /// Where it meets the cliff: the middle of its opening on the cliff's edge, in world
    /// cells.
    pub x: i32,
    pub z: i32,
    /// The way it falls: straight out from the cliff.
    pub fall: Fall,
    /// Cells across, [`LEAST`] to [`MOST`], even (its sides on the cells' edges).
    pub width: u8,
    /// Cells along its fall, [`LEAST`] to [`MOST`].
    pub length: u8,
    /// Cells of its length cut into the plateau: 0 lies all before the cliff, `length`
    /// all in a notch.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cut: u8,
    #[serde(default)]
    pub edges: Edges,
}

/// What a ramp is, wherever it goes: what the Ramp tool holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub width: u8,
    pub length: u8,
    pub cut: u8,
    pub edges: Edges,
}

impl Default for Stamp {
    fn default() -> Self {
        Self {
            width: 12,
            length: 12,
            cut: 0,
            edges: Edges::Straight,
        }
    }
}

impl Ramp {
    pub fn stamp(&self) -> Stamp {
        Stamp {
            width: self.width,
            length: self.length,
            cut: self.cut,
            edges: self.edges,
        }
    }

    /// This ramp with `stamp`'s size and edges.
    pub fn with(self, stamp: Stamp) -> Self {
        Self {
            width: stamp.width,
            length: stamp.length,
            cut: stamp.cut,
            edges: stamp.edges,
            ..self
        }
    }

    /// Its frame.
    pub fn frame(&self) -> Frame {
        let (dx, dz) = self.fall.vector();
        let (unit, block) = if self.fall.diagonal() {
            (std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::SQRT_2)
        } else {
            (1.0, 1.0)
        };
        let width = f32::from(self.width.clamp(LEAST, MOST));
        let length = f32::from(self.length.clamp(LEAST, MOST));
        let cut = f32::from(self.cut.min(self.length.clamp(LEAST, MOST)));
        Frame {
            origin: [self.x as f32, self.z as f32],
            d: [dx as f32 * unit, dz as f32 * unit],
            n: [-dz as f32 * unit, dx as f32 * unit],
            block,
            half: width * block / 2.0,
            length: length * block,
            cut: cut * block,
        }
    }

    /// The levels it joins on `blocks`: the plateau's behind its edge, the ground's
    /// beyond its foot.
    pub fn levels(&self, blocks: &Blocks) -> (u8, u8) {
        let f = self.frame();
        let top = block_at(blocks, f.world(-0.5, 0.0)).level;
        let bottom = block_at(blocks, f.world(f.front() + 0.5, 0.0)).level;
        (top, bottom)
    }

    /// Its ground as laid on `blocks`.
    pub fn laid(&self, blocks: &Blocks) -> Laid {
        let (top, bottom) = self.levels(blocks);
        Laid::new(*self, top, bottom)
    }
}

/// A ramp's own coordinates: `s` down its fall from the cliff's edge, `t` across it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Where it meets the cliff, world cells.
    pub origin: [f32; 2],
    /// Unit vectors down its fall and across it.
    pub d: [f32; 2],
    pub n: [f32; 2],
    /// Cells a step of its size spans along `d` and `n`.
    pub block: f32,
    /// Half its width, its length and how far it is cut into the plateau, cells.
    pub half: f32,
    pub length: f32,
    pub cut: f32,
}

impl Frame {
    /// (`s`, `t`) of world point (`wx`, `wz`).
    pub fn st(&self, wx: f32, wz: f32) -> (f32, f32) {
        let (px, pz) = (wx - self.origin[0], wz - self.origin[1]);
        (
            px * self.d[0] + pz * self.d[1],
            px * self.n[0] + pz * self.n[1],
        )
    }

    /// The world point at (`s`, `t`).
    pub fn world(&self, s: f32, t: f32) -> [f32; 2] {
        [
            self.origin[0] + self.d[0] * s + self.n[0] * t,
            self.origin[1] + self.d[1] * s + self.n[1] * t,
        ]
    }

    /// How far its foot lies before the cliff's edge.
    pub fn front(&self) -> f32 {
        self.length - self.cut
    }
}

/// The shape of a natural ramp's foot, in one place (D160): its spill reaches out past
/// the middle no steeper than [`FLANK`] a cell; across the front it is straight, a little
/// wider than the middle, and from there a quarter ellipse runs back to the cliff,
/// meeting it at a right angle.
pub struct Foot {
    /// How much further out than it must the spill reaches at the cliff (a wider, flatter
    /// arc).
    pub side: f32,
    /// Cells past the middle the straight front reaches on each side.
    pub front: f32,
    /// The least spill at the cliff, cells.
    pub least: f32,
    /// How much steeper than its average the spill's profile is at its steepest (a
    /// smoothstep's 1.5).
    pub peak: f32,
}

/// The foot's numbers.
pub const FOOT: Foot = Foot {
    side: 1.25,
    front: 2.0,
    least: 2.0,
    peak: 1.5,
};

/// What a ramp makes of a cell (centre): its walkable middle, or its spill.
pub const MIDDLE: u8 = 1;
pub const SPILL: u8 = 2;

/// Behind a ramp's top, how far back the higher side's edge lies (D191): sampled across
/// the ramp every [`BACK_STEP`], 0 where the higher side starts at its top (a straight or
/// concave edge) or nowhere near. A placed ramp has none.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Back {
    /// `t` of the first sample.
    pub from: f32,
    /// Per sample, how far behind the top (`−cut` across the middle, the cliff's edge
    /// beside it) the higher side starts, cells.
    pub depth: Vec<f32>,
}

/// The spacing of a ramp's [`Back`] across it, cells.
pub const BACK_STEP: f32 = 0.25;

/// How far past the higher side's edge a ramp's back still raises the ground, cells: the
/// samples' slack (raising the higher side itself changes nothing).
const BACK_PAST: f32 = 0.25;

impl Back {
    /// How far behind the top the higher side starts at `t` (0 off the samples).
    pub fn at(&self, t: f32) -> f32 {
        let n = self.depth.len();
        if n == 0 {
            return 0.0;
        }
        let x = (t - self.from) / BACK_STEP;
        if x < 0.0 || x > (n - 1) as f32 {
            return 0.0;
        }
        let i = (x.floor() as usize).min(n - 1);
        let j = (i + 1).min(n - 1);
        let f = x - i as f32;
        self.depth[i] + (self.depth[j] - self.depth[i]) * f
    }

    /// The deepest it reaches, cells.
    pub fn deepest(&self) -> f32 {
        self.depth.iter().copied().fold(0.0, f32::max)
    }
}

/// A ramp laid between its two levels.
#[derive(Debug, Clone, PartialEq)]
pub struct Laid {
    pub ramp: Ramp,
    pub frame: Frame,
    /// The levels it joins.
    pub top: u8,
    pub bottom: u8,
    /// Their heights, metres.
    high: f32,
    low: f32,
    /// How far its spill reaches past the middle at the cliff (0 with straight edges).
    pub spread: f32,
    /// Behind its top, the ground up to the higher side's edge (ramps on outlines).
    pub back: Back,
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A hair, cells: points this close to an edge of the ramp are on it.
const EPSILON: f32 = 1e-3;

impl Laid {
    pub fn new(ramp: Ramp, top: u8, bottom: u8) -> Self {
        Self::framed(ramp, ramp.frame(), top, bottom)
    }

    /// A ramp of `ramp`'s edges laid in `frame` (a ramp on an outline's edge falls at any
    /// angle, D191).
    pub fn framed(ramp: Ramp, frame: Frame, top: u8, bottom: u8) -> Self {
        let high = BASE_HEIGHT + f32::from(top) * LEVEL_HEIGHT;
        let low = BASE_HEIGHT + f32::from(bottom.min(top)) * LEVEL_HEIGHT;
        let mut laid = Self {
            ramp,
            frame,
            top,
            bottom,
            high,
            low,
            spread: 0.0,
            back: Back::default(),
        };
        if ramp.edges == Edges::Natural && frame.front() > EPSILON {
            let rise = laid.plane(0.0) - low;
            laid.spread = (FOOT.side * FOOT.peak * rise / FLANK).max(FOOT.front + FOOT.least);
        }
        laid
    }

    /// Where its top lies at `t`: `−cut` across the middle, the cliff's edge beside it.
    pub fn top(&self, t: f32) -> f32 {
        if t.abs() <= self.frame.half + EPSILON {
            -self.frame.cut
        } else {
            0.0
        }
    }

    /// How far across its ground reaches at its top: the middle and its spill there.
    pub fn span(&self) -> f32 {
        self.frame.half + self.spread
    }

    /// The spill's height `across - half` past the middle at `s`, `reach` its reach there.
    fn spill(&self, s: f32, past: f32, reach: f32) -> f32 {
        self.low + (self.plane(s) - self.low) * (1.0 - smoothstep(past / reach))
    }

    /// Whether (`s`, `t`), behind its top, lies before the higher side's edge (`slack`
    /// past it).
    fn behind(&self, s: f32, t: f32, slack: f32) -> bool {
        let depth = self.back.at(t);
        depth > 0.0 && t.abs() < self.span() && s >= self.top(t) - depth - slack
    }

    /// Its middle's height at `s`.
    pub fn plane(&self, s: f32) -> f32 {
        let f = &self.frame;
        let fall = ((s + f.cut) / f.length.max(0.01)).clamp(0.0, 1.0);
        self.high - (self.high - self.low) * fall
    }

    /// How far past the middle the spill reaches at `s` (0 off the part before the cliff).
    pub fn reach(&self, s: f32) -> f32 {
        let front = self.frame.front();
        if self.spread <= 0.0 || s < 0.0 || s > front {
            return 0.0;
        }
        let x = s / front;
        FOOT.front + (self.spread - FOOT.front) * (1.0 - x * x).max(0.0).sqrt()
    }

    /// The ground at (`s`, `t`), if the ramp makes it: its height and whether it replaces
    /// the blocks' ground there (the middle) or only raises it (the spill).
    pub fn height(&self, s: f32, t: f32) -> Option<(f32, bool)> {
        let f = &self.frame;
        let across = t.abs();
        let middle = across <= f.half + EPSILON;
        // Behind its top (the cliff's own edge too, beside the middle), up to the higher
        // side's edge: the ground it reaches there, only raised (the higher side keeps its
        // own).
        if (middle && s < -f.cut - EPSILON) || (!middle && s <= EPSILON) {
            if !self.behind(s, t, BACK_PAST) {
                return None;
            }
            return Some(if middle {
                (self.high, false)
            } else {
                (self.spill(0.0, across - f.half, self.spread), false)
            });
        }
        if s > f.front() + EPSILON {
            return None;
        }
        if middle {
            return Some((self.plane(s), true));
        }
        let reach = self.reach(s);
        if reach <= 0.0 {
            return None;
        }
        let past = across - f.half;
        (past < reach).then(|| (self.spill(s, past, reach), false))
    }

    /// What it makes of the cell whose centre is at (`s`, `t`).
    pub fn cell(&self, s: f32, t: f32) -> u8 {
        let f = &self.frame;
        let across = t.abs();
        if s > -f.cut && s < f.front() && across < f.half {
            MIDDLE
        } else if s > 0.0 && s < f.front() && across >= f.half && across - f.half < self.reach(s) {
            SPILL
        } else if s <= self.top(t) && self.behind(s, t, 0.0) {
            if across < f.half { MIDDLE } else { SPILL }
        } else {
            0
        }
    }

    /// The world box it may touch, a cell round: (x0, z0, x1, z1).
    pub fn bounds(&self) -> [f32; 4] {
        let f = &self.frame;
        let side = f.half + self.spread + 1.0;
        let deepest = self.back.deepest();
        let back = if deepest > 0.0 {
            deepest + BACK_PAST
        } else {
            0.0
        };
        let rear = -f.cut - 1.0 - back;
        let corners = [
            f.world(rear, -side),
            f.world(rear, side),
            f.world(f.front() + 1.0, -side),
            f.world(f.front() + 1.0, side),
        ];
        corners
            .iter()
            .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            })
    }

    /// The cells (halo-relative, `n` per side) in its bounds, clamped to the map.
    fn cell_range(&self, n: i32) -> (std::ops::Range<i32>, std::ops::Range<i32>) {
        let halo = MAP_HALO as f32;
        let b = self.bounds();
        let lo = |v: f32| ((v + halo).floor() as i32).clamp(0, n);
        let hi = |v: f32| ((v + halo).ceil() as i32 + 1).clamp(0, n);
        (lo(b[0])..hi(b[2]), lo(b[1])..hi(b[3]))
    }
}

/// The block at world point `p`: its cell's, or what its cut gives there.
pub fn block_at(blocks: &Blocks, p: [f32; 2]) -> Block {
    let halo = MAP_HALO as f32;
    let (fx, fz) = (p[0] + halo, p[1] + halo);
    let (x, z) = (fx.floor(), fz.floor());
    blocks.sample(
        x as i32,
        z as i32,
        (fx - x).clamp(0.01, 0.99),
        (fz - z).clamp(0.01, 0.99),
    )
}

/// What every ramp of a map makes ([`Blocks::ramp_ground`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Ground {
    /// Vertices per side (`side + 1`).
    pub vertices: usize,
    /// Per terrain vertex (row index z), the ramps' ground, `f32::NEG_INFINITY` where none.
    pub heights: Vec<f32>,
    /// Whether that ground replaces the blocks' (a middle) or only raises it (a spill).
    pub replace: Vec<bool>,
    /// Per cell, [`MIDDLE`], [`SPILL`] or 0.
    pub cells: Vec<u8>,
}

impl Ground {
    /// The ground at vertex (`vx`, `vz`) and whether it replaces the blocks'.
    pub fn at(&self, vx: i32, vz: i32) -> Option<(f32, bool)> {
        let n = self.vertices as i32;
        if vx < 0 || vz < 0 || vx >= n || vz >= n {
            return None;
        }
        let i = (vz * n + vx) as usize;
        let h = self.heights[i];
        (h > f32::NEG_INFINITY).then(|| (h, self.replace[i]))
    }

    /// The vertex's height over the blocks' `base` there.
    pub fn over(&self, vx: i32, vz: i32, base: f32) -> f32 {
        match self.at(vx, vz) {
            Some((h, true)) => h,
            Some((h, false)) => h.max(base),
            None => base,
        }
    }

    /// What the ramps make of cell (`cx`, `cz`).
    pub fn cell(&self, cx: i32, cz: i32) -> u8 {
        let n = self.vertices as i32 - 1;
        if cx < 0 || cz < 0 || cx >= n || cz >= n {
            return 0;
        }
        self.cells[(cz * n + cx) as usize]
    }

    /// The kind a cell takes for the generator: a ramp's on the middle, a hill's on the
    /// spill.
    pub fn kind(&self, cx: i32, cz: i32) -> Option<BlockKind> {
        match self.cell(cx, cz) {
            MIDDLE => Some(BlockKind::Ramp),
            SPILL => Some(BlockKind::Slope),
            _ => None,
        }
    }
}

impl Blocks {
    /// What the map's ramps make, when it has any: each laid in order, a later one over an
    /// earlier where they meet (the map check refuses that).
    pub fn ramp_ground(&self) -> Option<Ground> {
        let laid = self.laid_ramps();
        if laid.is_empty() {
            return None;
        }
        let _span = tracing::info_span!("blocks_ramps").entered();
        let cells = self.side as i32;
        let vertices = (cells + 1) as usize;
        let mut out = Ground {
            vertices,
            heights: vec![f32::NEG_INFINITY; vertices * vertices],
            replace: vec![false; vertices * vertices],
            cells: vec![0; (cells * cells) as usize],
        };
        let halo = MAP_HALO as f32;
        for laid in laid {
            let (xs, zs) = laid.cell_range(cells);
            for vz in zs.start..=zs.end.min(cells) {
                for vx in xs.start..=xs.end.min(cells) {
                    let (s, t) = laid.frame.st(vx as f32 - halo, vz as f32 - halo);
                    if let Some((h, replace)) = laid.height(s, t) {
                        let i = vz as usize * vertices + vx as usize;
                        out.heights[i] = h;
                        out.replace[i] = replace;
                    }
                }
            }
            for cz in zs.clone() {
                for cx in xs.clone() {
                    let (s, t) = laid
                        .frame
                        .st(cx as f32 + 0.5 - halo, cz as f32 + 0.5 - halo);
                    let made = laid.cell(s, t);
                    if made != 0 {
                        out.cells[(cz * cells + cx) as usize] = made;
                    }
                }
            }
        }
        Some(out)
    }

    /// Every ramp as laid: the placed ones in order, then those on outlines (D191).
    pub fn laid_ramps(&self) -> Vec<Laid> {
        let mut out: Vec<Laid> = self.ramps.iter().map(|r| r.laid(self)).collect();
        for r in &self.curves.ramps {
            if let Some(o) = self.outlines.iter().find(|o| o.id == r.outline)
                && o.points.len() >= 3
            {
                out.push(r.laid(self, o));
            }
        }
        out
    }

    /// The ramp whose ground covers world point (`wx`, `wz`), the last laid first.
    pub fn ramp_under(&self, wx: f32, wz: f32) -> Option<usize> {
        self.ramps.iter().enumerate().rev().find_map(|(i, r)| {
            let laid = r.laid(self);
            let (s, t) = laid.frame.st(wx, wz);
            (laid.cell(s, t) != 0).then_some(i)
        })
    }
}

/// Why a ramp cannot stand where it is.
pub type Refusal = String;

/// A ramp where it would go, and the levels it joins there or why it cannot stand.
pub type Located = (Ramp, Result<(u8, u8), Refusal>);

/// Whether a cell's ground can carry a ramp.
fn open(kind: BlockKind) -> bool {
    matches!(kind, BlockKind::Ground | BlockKind::Ice)
}

/// Whether `ramp` meets a cliff's edge across its whole opening, falling straight out
/// from it, and the plateau's level there.
fn edge(blocks: &Blocks, ramp: &Ramp) -> Option<u8> {
    let f = ramp.frame();
    let mut top = None;
    let steps = (f.half * 2.0).round() as i32;
    for k in 0..steps {
        let t = -f.half + k as f32 + 0.5;
        let behind = block_at(blocks, f.world(-0.5, t));
        let before = block_at(blocks, f.world(0.5, t));
        if !open(behind.kind) || before.depth() >= behind.depth() {
            return None;
        }
        match top {
            None => top = Some(behind.level),
            Some(l) if l != behind.level => return None,
            _ => {}
        }
    }
    top
}

/// Whether its opening's ends fall on the cells' corners, so its sides keep to the
/// blocks' grid (an even width about a cell corner).
fn on_lattice(ramp: &Ramp) -> bool {
    let f = ramp.frame();
    [-f.half, f.half].into_iter().all(|t| {
        let p = f.world(0.0, t);
        p.iter().all(|&c| (c - c.round()).abs() < 1e-3)
    })
}

/// Whether `ramp` can stand on `blocks` beside the `others` (their ground cells, from
/// [`occupied`]), and the levels it joins when it can.
pub fn fit(blocks: &Blocks, ramp: &Ramp, others: &[u8]) -> Result<(u8, u8), Refusal> {
    if !(LEAST..=MOST).contains(&ramp.width) || !(LEAST..=MOST).contains(&ramp.length) {
        return Err(format!("Width and length are {LEAST} to {MOST} cells"));
    }
    if ramp.cut > ramp.length {
        return Err("Cut deeper than it is long".into());
    }
    if !on_lattice(ramp) {
        return Err("Needs an even width".into());
    }
    let Some(top) = edge(blocks, ramp) else {
        return Err("Needs a cliff edge".into());
    };
    let laid = ramp.laid(blocks);
    let bottom = laid.bottom;
    if bottom >= top
        || !open(block_at(blocks, laid.frame.world(laid.frame.front() + 0.5, 0.0)).kind)
    {
        return Err("Needs open ground below".into());
    }
    let levels = top - bottom;
    let needs = levels * CELLS_PER_LEVEL;
    if ramp.length < needs {
        return Err(format!("Too short: needs {needs} cells"));
    }
    let laid = Laid::new(*ramp, top, bottom);
    let cells = blocks.side as i32;
    let halo = MAP_HALO as i32;
    let map = halo..cells - halo;
    let [x0, z0, x1, z1] = laid.bounds();
    let inside = |v: f32| v >= 0.0 && v <= (cells - 2 * halo) as f32;
    if !(inside(x0) && inside(z0) && inside(x1) && inside(z1)) {
        return Err("Off the map".into());
    }
    let f = &laid.frame;
    let (xs, zs) = laid.cell_range(cells);
    for cz in zs {
        for cx in xs.clone() {
            let (s, t) = f.st((cx - halo) as f32 + 0.5, (cz - halo) as f32 + 0.5);
            let made = laid.cell(s, t);
            let across = t.abs();
            // The plateau it is cut into, and the ground beside and behind its top.
            let plateau = s < 0.0 && s > -f.cut - 1.0 && across < f.half + 1.0;
            // The ground it stands on before the cliff, and beside its straight sides.
            let below = s > 0.0 && (made != 0 || (s < f.front() + 1.0 && across < f.half + 1.0));
            if !(plateau || below || made != 0) {
                continue;
            }
            if !map.contains(&cx) || !map.contains(&cz) {
                return Err("Off the map".into());
            }
            let block = blocks.at(cx, cz);
            if block.kind.sloped()
                || others
                    .get((cz * cells + cx) as usize)
                    .is_some_and(|&o| o != 0)
            {
                return Err("Overlaps another ramp".into());
            }
            if plateau && (!open(block.kind) || block.level != top) {
                return Err("Needs open ground on the plateau".into());
            }
            if below && (!open(block.kind) || block.level != bottom) {
                return Err("Needs open, even ground below".into());
            }
        }
    }
    Ok((top, bottom))
}

/// The cells the ramps of `blocks` other than `except` make (0 where none), for [`fit`].
pub fn occupied(blocks: &Blocks, except: Option<usize>) -> Vec<u8> {
    let mut others = blocks.clone();
    if let Some(i) = except
        && i < others.ramps.len()
    {
        others.ramps.remove(i);
    }
    others
        .ramp_ground()
        .map_or_else(Vec::new, |ground| ground.cells)
}

/// Where a ramp of `stamp` goes near world point `pointer`: the nearest spot on a cliff's
/// edge whose middle lies within `reach` cells of it, falling straight out from the
/// edge, where it fits; else the nearest such spot with why it does not fit; `None` with
/// no cliff's edge near.
pub fn locate(
    blocks: &Blocks,
    pointer: [f32; 2],
    stamp: Stamp,
    reach: f32,
    others: &[u8],
) -> Option<Located> {
    let _span = tracing::info_span!("ramp_locate").entered();
    let stamp = Stamp {
        width: stamp.width.clamp(LEAST, MOST),
        length: stamp.length.clamp(LEAST, MOST),
        cut: stamp.cut.min(stamp.length.clamp(LEAST, MOST)),
        ..stamp
    };
    // Candidates: every cell corner whose middle is in reach (a diagonal edge of cut
    // blocks runs through corners of either parity), each way it may fall, that meets an
    // edge; nearest first, ties in a fixed order.
    let longest = f32::from(stamp.length) * std::f32::consts::SQRT_2;
    let window = (reach + longest).ceil() as i32;
    let (px, pz) = (pointer[0].round() as i32, pointer[1].round() as i32);
    let mut found: Vec<(i64, usize, i32, i32, Ramp)> = Vec::new();
    for z in pz - window..=pz + window {
        for x in px - window..=px + window {
            for (k, fall) in Fall::ALL.into_iter().enumerate() {
                let ramp = Ramp {
                    x,
                    z,
                    fall,
                    width: stamp.width,
                    length: stamp.length,
                    cut: stamp.cut,
                    edges: stamp.edges,
                };
                let f = ramp.frame();
                let middle = f.world((f.front() - f.cut) / 2.0, 0.0);
                let (dx, dz) = (middle[0] - pointer[0], middle[1] - pointer[1]);
                let d2 = dx * dx + dz * dz;
                if d2 > reach * reach {
                    continue;
                }
                // Cheap first: the edge under its middle.
                let behind = block_at(blocks, f.world(-0.5, 0.0));
                let before = block_at(blocks, f.world(0.5, 0.0));
                if !open(behind.kind) || before.depth() >= behind.depth() {
                    continue;
                }
                if !on_lattice(&ramp) || edge(blocks, &ramp).is_none() {
                    continue;
                }
                found.push(((d2 * 64.0).round() as i64, k, z, x, ramp));
            }
        }
    }
    found.sort_by_key(|&(d, k, z, x, _)| (d, k, z, x));
    let mut nearest = None;
    for &(.., ramp) in &found {
        match fit(blocks, &ramp, others) {
            Ok(levels) => return Some((ramp, Ok(levels))),
            Err(why) if nearest.is_none() => nearest = Some((ramp, Err(why))),
            Err(_) => {}
        }
    }
    nearest
}

/// What the map check finds wrong with a map's ramps: each must stand on a cliff's edge,
/// on the map, long enough to walk, clear of the others.
pub fn check(blocks: &Blocks) -> Vec<String> {
    (0..blocks.ramps.len())
        .filter_map(|i| {
            let ramp = &blocks.ramps[i];
            fit(blocks, ramp, &occupied(blocks, Some(i)))
                .err()
                .map(|why| format!("The ramp at {}, {}: {why}", ramp.x, ramp.z))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::blocks::Cut;

    /// A plateau at `top` west of block column `edge`, the plain (level 1) east: the
    /// cliff's edge at world x `edge − 16`.
    fn cliff(edge: i32, top: u8) -> Blocks {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 0..edge {
                blocks.set(x, z, Block::ground(top));
            }
        }
        blocks
    }

    fn east(x: i32, z: i32, stamp: Stamp) -> Ramp {
        Ramp {
            x,
            z,
            fall: Fall::E,
            width: LEAST,
            length: LEAST,
            cut: 0,
            edges: Edges::Straight,
        }
        .with(stamp)
    }

    fn height(blocks: &Blocks, wx: i32, wz: i32) -> f32 {
        let t = blocks.terrain(256);
        let n = t.vertices() as i32;
        let i = ((wz + MAP_HALO as i32) * n + wx + MAP_HALO as i32) as usize * 4;
        f32::from_le_bytes(t.heights.0[i..i + 4].try_into().unwrap())
    }

    #[test]
    fn a_ramp_locks_onto_the_nearest_edge_falling_straight_out() {
        // The edge at world x 104 (block 120).
        let blocks = cliff(120, 2);
        let stamp = Stamp {
            width: 12,
            length: 12,
            ..Stamp::default()
        };
        let (ramp, fit) = locate(&blocks, [110.0, 51.0], stamp, 16.0, &[]).unwrap();
        assert_eq!((ramp.x, ramp.fall), (104, Fall::E), "{ramp:?}");
        assert_eq!(fit, Ok((2, 1)));
        // Far from any cliff there is nowhere.
        assert!(locate(&blocks, [200.0, 200.0], stamp, 16.0, &[]).is_none());
    }

    #[test]
    fn a_glued_ramp_rises_from_the_plain_to_the_edge_and_walks() {
        let mut blocks = cliff(120, 2);
        let before = blocks.terrain(256);
        let ramp = east(
            104,
            50,
            Stamp {
                width: 12,
                length: 12,
                ..Stamp::default()
            },
        );
        assert_eq!(fit(&blocks, &ramp, &[]), Ok((2, 1)));
        blocks.ramps.push(ramp);
        let top = BASE_HEIGHT + 2.0 * LEVEL_HEIGHT;
        let foot = BASE_HEIGHT + LEVEL_HEIGHT;
        assert_eq!(height(&blocks, 104, 50), top, "it meets the edge");
        assert_eq!(height(&blocks, 116, 50), foot, "and the plain at its foot");
        let mut previous = top;
        for x in 105..=116 {
            let h = height(&blocks, x, 50);
            assert!(
                previous - h < 0.9 && previous >= h,
                "a step of {} at {x}",
                previous - h
            );
            previous = h;
        }
        // Beside it the cliff stands as it was.
        assert_eq!(height(&blocks, 104, 30), top);
        assert_eq!(height(&blocks, 105, 30), foot);
        // Removing it leaves the ground exactly as it was.
        blocks.ramps.clear();
        assert_eq!(blocks.terrain(256), before);
    }

    #[test]
    fn a_cut_ramp_lies_in_a_notch_and_meets_the_plain_at_the_edge() {
        let mut blocks = cliff(120, 2);
        let ramp = east(
            104,
            50,
            Stamp {
                width: 12,
                length: 12,
                cut: 12,
                ..Stamp::default()
            },
        );
        assert_eq!(fit(&blocks, &ramp, &[]), Ok((2, 1)));
        blocks.ramps.push(ramp);
        let top = BASE_HEIGHT + 2.0 * LEVEL_HEIGHT;
        let foot = BASE_HEIGHT + LEVEL_HEIGHT;
        assert_eq!(height(&blocks, 92, 50), top, "its top on the plateau");
        assert_eq!(height(&blocks, 104, 50), foot, "its foot at the edge");
        assert_eq!(height(&blocks, 106, 50), foot, "nothing before the cliff");
        // The notch's walls: the plateau beside it keeps its height.
        assert_eq!(height(&blocks, 98, 57), top);
        assert!(height(&blocks, 98, 57) - height(&blocks, 98, 56) > 1.0);
    }

    #[test]
    fn a_natural_ramp_spills_gently_and_meets_the_cliff_square() {
        let mut blocks = cliff(120, 2);
        let ramp = east(
            104,
            48,
            Stamp {
                width: 8,
                length: 16,
                cut: 8,
                edges: Edges::Natural,
            },
        );
        assert_eq!(fit(&blocks, &ramp, &[]), Ok((2, 1)));
        blocks.ramps.push(ramp);
        let t = blocks.terrain(256);
        let n = t.vertices() as i32;
        let h = |x: i32, z: i32| {
            let i = ((z + 16) * n + x + 16) as usize * 4;
            f32::from_le_bytes(t.heights.0[i..i + 4].try_into().unwrap())
        };
        let foot = BASE_HEIGHT + LEVEL_HEIGHT;
        // Its spill rises above the plain beside its middle, before the cliff.
        assert!(h(106, 54) > foot + 0.2, "spilled beside it");
        // Before the cliff, no step on its spill steeper than its flank.
        for z in 30..=70 {
            for x in 106..=114 {
                for (nx, nz) in [(x + 1, z), (x, z + 1)] {
                    let step = (h(nx, nz) - h(x, z)).abs();
                    assert!(step <= FLANK + 0.05, "a step of {step} at {x}, {z}");
                }
            }
        }
        // The cliff's edge keeps the plateau's top beside the opening.
        assert_eq!(h(104, 58), BASE_HEIGHT + 2.0 * LEVEL_HEIGHT);
        // Its middle is the plane, no spill on it, and the cells know what they are.
        let ground = blocks.ramp_ground().unwrap();
        assert_eq!(ground.cell(105 + 16, 48 + 16), MIDDLE);
        assert_eq!(ground.cell(105 + 16, 54 + 16), SPILL);
        assert_eq!(ground.cell(100 + 16, 54 + 16), 0, "no spill in the plateau");
    }

    #[test]
    fn a_ramp_climbs_several_levels_only_when_long_enough() {
        let blocks = cliff(120, 4);
        let short = east(
            104,
            50,
            Stamp {
                width: 12,
                length: 8,
                ..Stamp::default()
            },
        );
        assert_eq!(
            fit(&blocks, &short, &[]),
            Err("Too short: needs 24 cells".into())
        );
        let long = Ramp {
            length: 24,
            ..short
        };
        assert_eq!(fit(&blocks, &long, &[]), Ok((4, 1)));
    }

    #[test]
    fn a_ramp_refuses_what_it_cannot_stand_on() {
        let blocks = cliff(120, 2);
        let stamp = Stamp {
            width: 12,
            length: 12,
            ..Stamp::default()
        };
        // Not on the edge, falling into the plateau, off the lattice.
        assert!(fit(&blocks, &east(100, 50, stamp), &[]).is_err());
        assert!(
            fit(
                &blocks,
                &Ramp {
                    fall: Fall::W,
                    ..east(104, 50, stamp)
                },
                &[]
            )
            .is_err()
        );
        assert_eq!(
            fit(&blocks, &east(104, 52, Stamp { width: 11, ..stamp }), &[]),
            Err("Needs an even width".into())
        );
        // Over another.
        let mut two = blocks.clone();
        two.ramps.push(east(104, 50, stamp));
        let others = occupied(&two, None);
        assert_eq!(
            fit(&two, &east(104, 54, stamp), &others),
            Err("Overlaps another ramp".into())
        );
        assert_eq!(check(&two), Vec::<String>::new());
    }

    #[test]
    fn a_ramp_meets_a_diagonal_edge_of_cut_blocks() {
        // A plateau north-west of the diagonal x + z = 240 (blocks), its corners cut.
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 0..side {
                if x + z < 240 {
                    blocks.set(x, z, Block::ground(2));
                } else if x + z == 240 {
                    blocks.set(
                        x,
                        z,
                        Block {
                            cut: Cut::SouthEast,
                            ..Block::ground(2)
                        },
                    );
                }
            }
        }
        let stamp = Stamp {
            width: 8,
            length: 8,
            ..Stamp::default()
        };
        let (ramp, fit) = locate(&blocks, [110.0, 110.0], stamp, 20.0, &[]).unwrap();
        assert_eq!(ramp.fall, Fall::Se, "{ramp:?} {fit:?}");
        assert_eq!(fit, Ok((2, 1)));
    }

    #[test]
    fn ramps_survive_the_map_format() {
        let ramp = Ramp {
            x: 104,
            z: 50,
            fall: Fall::Se,
            width: 8,
            length: 12,
            cut: 4,
            edges: Edges::Natural,
        };
        let json = serde_json::to_value(ramp).unwrap();
        assert_eq!(json["fall"], "se");
        assert_eq!(json["edges"], "natural");
        assert_eq!(serde_json::from_value::<Ramp>(json).unwrap(), ramp);
    }
}
