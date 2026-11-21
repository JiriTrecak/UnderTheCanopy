//! The curves laid over the outlines (D191, phases 2 and 3, and hills), kept in
//! `terrain/curves.json` (`{"lakes": […], "ramps": […], "rivers": […], "hills": […]}`, each
//! list left out while empty, the file absent without any):
//!
//! - **Lakes**: an outline of kind `water` takes a free `surface` (metres) and a `depth`
//!   from its lake ([`Lake`], keyed by the outline's id). Its cells become water, shallow
//!   when the depth is at most wading depth, else deep, at the level whose water lies
//!   nearest the surface (so the generator reads them as any water); the water's surface
//!   and bed are the lake's own, not the level's (D141's quarter level). Its edges are
//!   sheer. A water outline without a lake is deep water at its own level.
//! - **Ramps on outlines** ([`EdgeRamp`]): today's ramps (D160) on an outline's edge at any
//!   angle, falling straight out from the curve (or into it) where they stand, sized in
//!   metres. Each keeps its outline's id and its place along the curve, so moving the
//!   outline's points moves it; their ground is made as every placed ramp's is
//!   ([`super::blocks::Blocks::ramp_ground`]).
//! - **Rivers** ([`River`]): open curves whose control points each carry a surface height,
//!   a width and a depth, interpolated along the curve. Cells whose middle lies within the
//!   river's width take water, their level from the surface; the water's surface and bed
//!   come from the curve vertex by vertex, so the surface slopes along the river. Where its
//!   surface falls more than [`FALL_DROP`] within [`FALL_RUN`] along the course the river
//!   is a **waterfall** there (the stretches steeper than one in two): its cells are deep,
//!   white, and foam spreads over [`FOAM_REACH`] below it. Where it is no deeper than
//!   wading depth it is a **ford**: shallow water whose surface lies [`FORD_BELOW`] under
//!   its level's ground, so its banks meet the water without a step and units wade across.
//!   The flow runs along the curve downhill into `water-flow.grid` (x, z, foam).
//! - **Hills** ([`Hill`]): closed curves raising (or sinking) the sculpted shape (D122)
//!   inside them by `height`, eased in over `falloff` metres from the curve. They add to
//!   the shape the brushes made, easing out to nothing near locked corners (water, ice,
//!   ramps, voids), so removing one gives the shape back as it was.
//!
//! Everything here is made into the cells and grids the map stores (blocks, heights,
//! water, flow, shape): the simulation never reads the curves. Plain `f64` arithmetic and
//! `sqrt` only, in index order.

use super::MAP_HALO;
use super::blocks::{
    BASE_HEIGHT, Block, BlockKind, Blocks, Cut, LEVEL_HEIGHT, MAX_LEVEL, SHALLOW_DEPTH, WATER_BELOW,
};
use super::outline::{self, Outline, OutlineKind, Sample, V};
use super::ramp::{self, Edges, Fall, Frame, LEAST, MOST, Ramp};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The curves of a map besides its outlines.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Curves {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lakes: Vec<Lake>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ramps: Vec<EdgeRamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rivers: Vec<River>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hills: Vec<Hill>,
}

impl Eq for Curves {}

impl Curves {
    pub fn is_empty(&self) -> bool {
        self.lakes.is_empty()
            && self.ramps.is_empty()
            && self.rivers.is_empty()
            && self.hills.is_empty()
    }

    /// The lake of outline `id`.
    pub fn lake(&self, id: &str) -> Option<&Lake> {
        self.lakes.iter().find(|l| l.outline == id)
    }

    /// Lakes and ramps whose outline is gone (or, for a lake, no longer water) go too.
    pub fn prune(&mut self, outlines: &[Outline]) {
        let water = |id: &str| {
            outlines
                .iter()
                .any(|o| o.id == id && o.kind == OutlineKind::Water)
        };
        self.lakes.retain(|l| water(&l.outline));
        self.ramps
            .retain(|r| outlines.iter().any(|o| o.id == r.outline));
    }
}

// --- Lakes -----------------------------------------------------------------------------

/// The free water of an outline of kind `water`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lake {
    /// The outline's id.
    pub outline: String,
    /// The water's surface, metres.
    pub surface: f32,
    /// How deep its bed lies under the surface, metres.
    pub depth: f32,
}

/// The deepest water a lake or river may have, metres.
pub const MAX_DEPTH: f32 = 12.0;

/// The level whose water (a quarter level under it, D141) lies nearest `surface`.
pub fn level_for(surface: f32) -> u8 {
    ((surface + WATER_BELOW - BASE_HEIGHT) / LEVEL_HEIGHT)
        .round()
        .clamp(0.0, f32::from(MAX_LEVEL)) as u8
}

/// Shallow water to `depth` (wading depth at most), else deep.
pub fn water_kind(depth: f32) -> BlockKind {
    if depth <= SHALLOW_DEPTH + 1e-4 {
        BlockKind::Shallow
    } else {
        BlockKind::Deep
    }
}

impl Lake {
    pub fn kind(&self) -> BlockKind {
        water_kind(self.depth)
    }

    pub fn level(&self) -> u8 {
        level_for(self.surface)
    }

    pub fn bed(&self) -> f32 {
        self.surface - self.depth
    }
}

/// The block a cell inside `o` takes over `under`: its kind's, a lake's water at the level
/// nearest its surface.
pub fn outline_block(o: &Outline, lakes: &[Lake], under: Block) -> Block {
    let mut block = o.block(under);
    if o.kind == OutlineKind::Water
        && let Some(lake) = lakes.iter().find(|l| l.outline == o.id)
    {
        block.level = lake.level();
        block.kind = lake.kind();
    }
    block
}

// --- Ramps on outlines -----------------------------------------------------------------

/// Which way a ramp on an outline falls.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// Down out of the outline (a plateau's way down).
    #[default]
    Out,
    /// Down into it (a hollow's way in).
    In,
}

impl Direction {
    pub fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "out" | "outward" | "down" => Some(Direction::Out),
            "in" | "inward" | "into" => Some(Direction::In),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Direction::Out => "out",
            Direction::In => "in",
        }
    }
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// A ramp (D160) on an outline's edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EdgeRamp {
    /// The outline it stands on.
    pub outline: String,
    /// Where along the curve: control point `floor(along)` and the fraction of the way to
    /// the next (2.5 lies halfway from point 2 to point 3).
    pub along: f32,
    /// Metres across ([`LEAST`] to [`MOST`]).
    pub width: u8,
    /// Metres along its fall ([`LEAST`] to [`MOST`]); a level needs
    /// [`ramp::CELLS_PER_LEVEL`].
    pub length: u8,
    /// Metres of its length cut into the higher side.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cut: u8,
    #[serde(default)]
    pub edges: Edges,
    #[serde(default)]
    pub direction: Direction,
}

impl Eq for EdgeRamp {}

impl EdgeRamp {
    /// Its frame on `o`: from the curve at `along`, falling along the curve's normal there.
    pub fn frame(&self, o: &Outline) -> Frame {
        let along = f64::from(self.along);
        let (p, _) = o.at(along);
        let out = o.outward(along);
        let d = match self.direction {
            Direction::Out => out,
            Direction::In => [-out[0], -out[1]],
        };
        let length = f32::from(self.length.clamp(LEAST, MOST));
        Frame {
            origin: [p[0] as f32, p[1] as f32],
            d: [d[0] as f32, d[1] as f32],
            n: [-d[1] as f32, d[0] as f32],
            block: 1.0,
            half: f32::from(self.width.clamp(LEAST, MOST)) / 2.0,
            length,
            cut: f32::from(self.cut).min(length),
        }
    }

    /// The placed ramp nearest it (for what reads a ramp's fields: its size and edges).
    pub fn nominal(&self, frame: &Frame) -> Ramp {
        let (dx, dz) = (frame.d[0], frame.d[1]);
        let step = |v: f32| {
            if v > 0.38 {
                1
            } else if v < -0.38 {
                -1
            } else {
                0
            }
        };
        Ramp {
            x: frame.origin[0].round() as i32,
            z: frame.origin[1].round() as i32,
            fall: Fall::of(step(dx), step(dz)).unwrap_or(Fall::E),
            width: self.width,
            length: self.length,
            cut: self.cut,
            edges: self.edges,
        }
    }

    /// Its ground laid on `blocks` (its outline `o`), its back running to the curve.
    pub fn laid(&self, blocks: &Blocks, o: &Outline) -> ramp::Laid {
        let frame = self.frame(o);
        let top = ramp::block_at(blocks, frame.world(-1.0, 0.0)).level;
        let bottom = ramp::block_at(blocks, frame.world(frame.front() + 1.0, 0.0)).level;
        let mut laid = ramp::Laid::framed(self.nominal(&frame), frame, top, bottom);
        laid.back = self.back(&laid, o);
        laid
    }

    /// How far behind `laid`'s top the higher side of `o` starts, across its ground: where
    /// the curve bends away behind its straight top (a convex edge), the ground between
    /// them is the ramp's (D191). Straight across from the top, the first crossing of the
    /// curve, when the top lies on the lower side (outside the outline for a ramp falling
    /// out, inside for one falling in) and the curve is no further back than the ramp's
    /// ground is wide (no reaching round a bend for ground the ramp does not face).
    fn back(&self, laid: &ramp::Laid, o: &Outline) -> ramp::Back {
        let f = &laid.frame;
        let span = f64::from(laid.span());
        let step = f64::from(ramp::BACK_STEP);
        let count = (2.0 * span / step).floor() as usize + 1;
        let from = -span;
        let t_of = |k: usize| from + k as f64 * step;
        // Every crossing of the curve with each line across (`s` where it crosses).
        let mut crossings: Vec<Vec<f64>> = vec![Vec::new(); count];
        let (origin, d, n) = (
            [f64::from(f.origin[0]), f64::from(f.origin[1])],
            [f64::from(f.d[0]), f64::from(f.d[1])],
            [f64::from(f.n[0]), f64::from(f.n[1])],
        );
        let st = |p: V| {
            let (x, z) = (p[0] - origin[0], p[1] - origin[1]);
            (x * d[0] + z * d[1], x * n[0] + z * n[1])
        };
        let curve: Vec<(f64, f64)> = o.curve().iter().map(|c| st(c.p)).collect();
        for k in 0..curve.len() {
            let (a, b) = (curve[k], curve[(k + 1) % curve.len()]);
            let (lo, hi) = (a.1.min(b.1), a.1.max(b.1));
            if hi < from || lo > -from || a.1 == b.1 {
                continue;
            }
            let first = (((lo - from) / step).ceil().max(0.0)) as usize;
            for (i, line) in crossings.iter_mut().enumerate().skip(first) {
                let t = t_of(i);
                if t > hi {
                    break;
                }
                if (a.1 > t) != (b.1 > t) {
                    line.push(a.0 + (t - a.1) * (b.0 - a.0) / (b.1 - a.1));
                }
            }
        }
        let depth = crossings
            .iter()
            .enumerate()
            .map(|(i, line)| {
                let top = f64::from(laid.top(t_of(i) as f32));
                let inside = line.iter().filter(|&&s| s > top).count() % 2 == 1;
                let higher = match self.direction {
                    Direction::Out => inside,
                    Direction::In => !inside,
                };
                if higher {
                    return 0.0;
                }
                line.iter()
                    .copied()
                    .filter(|&s| s < top)
                    .reduce(f64::max)
                    .map(|edge| top - edge)
                    .filter(|&depth| depth <= span)
                    .unwrap_or(0.0) as f32
            })
            .collect();
        ramp::Back {
            from: from as f32,
            depth,
        }
    }
}

/// Whether ground of `kind` can carry a ramp's ends.
fn open(kind: BlockKind) -> bool {
    matches!(kind, BlockKind::Ground | BlockKind::Ice)
}

/// Whether `r` can stand on `blocks` (on its outline `o`) beside the other ramps' ground
/// cells `others` ([`ramp::occupied`]), and the levels it joins when it can.
pub fn edge_fit(
    blocks: &Blocks,
    r: &EdgeRamp,
    o: &Outline,
    others: &[u8],
) -> Result<(u8, u8), String> {
    if !(LEAST..=MOST).contains(&r.width) || !(LEAST..=MOST).contains(&r.length) {
        return Err(format!("Width and length are {LEAST} to {MOST} m"));
    }
    if r.cut > r.length {
        return Err("Cut deeper than it is long".into());
    }
    let laid = r.laid(blocks, o);
    let f = laid.frame;
    let high = ramp::block_at(blocks, f.world(-1.0, 0.0));
    let low = ramp::block_at(blocks, f.world(f.front() + 1.0, 0.0));
    // A ramp may run down into shallow water (a river's bank, as block ramps may).
    let foot = open(low.kind) || low.kind == BlockKind::Shallow;
    if !open(high.kind) || !foot || low.depth() >= high.depth() {
        return Err(match r.direction {
            Direction::Out => "Needs lower open ground outside the outline".into(),
            Direction::In => "Needs lower open ground inside the outline".into(),
        });
    }
    let needs = u32::from(high.level - low.level) * u32::from(ramp::CELLS_PER_LEVEL);
    if u32::from(r.length) < needs {
        return Err(format!("Too short: needs {needs} m"));
    }
    let cells = blocks.side as i32;
    let halo = MAP_HALO as i32;
    let [x0, z0, x1, z1] = laid.bounds();
    let inside = |v: f32| v >= 0.0 && v <= (cells - 2 * halo) as f32;
    if !(inside(x0) && inside(z0) && inside(x1) && inside(z1)) {
        return Err("Off the map".into());
    }
    let lo = |v: f32| ((v + halo as f32).floor() as i32).clamp(0, cells);
    let hi = |v: f32| ((v + halo as f32).ceil() as i32 + 1).clamp(0, cells);
    for cz in lo(z0)..hi(z1) {
        for cx in lo(x0)..hi(x1) {
            let (s, t) = f.st((cx - halo) as f32 + 0.5, (cz - halo) as f32 + 0.5);
            let made = laid.cell(s, t);
            if made == 0 {
                continue;
            }
            let block = blocks.at(cx, cz);
            if block.kind.sloped()
                || others
                    .get((cz * cells + cx) as usize)
                    .is_some_and(|&o| o != 0)
            {
                return Err("Overlaps another ramp".into());
            }
            // Within a metre of the curve its cells may lie either side; beyond it, the
            // ground it is cut into and the ground it stands on.
            // (Its back, behind its top, lies on the lower side by its making.)
            if made == ramp::MIDDLE
                && s < -1.0
                && s > -f.cut
                && (!open(block.kind) || block.level != high.level)
            {
                return Err("Needs open ground where it is cut in".into());
            }
            if s > 1.0 && block.kind.closed() {
                return Err("Needs open ground below".into());
            }
        }
    }
    Ok((high.level, low.level))
}

/// After the outlines changed from `before`: a ramp whose outline gained or lost points
/// keeps its place on the ground (the nearest point of the new curve); one whose points
/// only moved stays at its place along the curve, so it moves with them.
pub fn follow(before: &[Outline], now: &[Outline], ramps: &mut [EdgeRamp]) {
    for r in ramps {
        let (Some(old), Some(new)) = (
            before.iter().find(|o| o.id == r.outline),
            now.iter().find(|o| o.id == r.outline),
        ) else {
            continue;
        };
        if old.points.len() == new.points.len() || old.points.len() < 3 || new.points.len() < 3 {
            continue;
        }
        let (p, _) = old.at(f64::from(r.along));
        if let Some((along, _)) = outline::nearest(&new.curve(), p) {
            r.along = along as f32;
        }
    }
}

// --- Rivers ----------------------------------------------------------------------------

/// A river: an open curve with a surface height, a width and a depth at each control
/// point (a shorter list repeats its last value), interpolated along the curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct River {
    pub id: String,
    /// Control points in world metres (x, z), from one end to the other.
    pub points: Vec<[f32; 2]>,
    /// The points that are corners.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sharp: Vec<usize>,
    /// The water's surface at each control point, metres.
    pub surface: Vec<f32>,
    /// Its width at each control point, metres.
    pub width: Vec<f32>,
    /// How deep its bed lies under the surface at each control point, metres.
    pub depth: Vec<f32>,
}

impl Eq for River {}

/// A river is a waterfall where its surface drops more than this (metres) within
/// [`FALL_RUN`] along its course; there, every stretch steeper than `FALL_DROP / FALL_RUN`
/// falls. A straight stretch between two control points falls when they lie closer than
/// twice its drop.
pub const FALL_DROP: f64 = 1.0;
/// See [`FALL_DROP`], metres along the course.
pub const FALL_RUN: f64 = 2.0;
/// How far a ford's surface (a river stretch no deeper than wading depth) lies under the
/// ground of its level, metres: its banks meet the water without a step.
pub const FORD_BELOW: f64 = 0.15;
/// Over how much more depth than wading depth a ford's surface eases back to the river's
/// own, metres.
pub const FORD_EASE: f64 = 0.5;
/// How far below a waterfall its foam spreads, metres.
pub const FOAM_REACH: f64 = 4.0;
/// The narrowest and widest river, metres.
pub const RIVER_WIDTH: (f32, f32) = (1.0, 64.0);

/// A point of a river's course, with what holds there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    pub p: V,
    pub surface: f64,
    pub half: f64,
    pub depth: f64,
    /// Downstream, a unit vector.
    pub dir: V,
    /// How steeply the surface falls, metres per metre.
    pub slope: f64,
    /// Part of a waterfall.
    pub falls: bool,
    /// A ford: shallow, its surface just under its level's ground ([`FORD_BELOW`]).
    pub ford: bool,
    /// Metres downstream of the nearest waterfall above it (infinite with none).
    pub below_falls: f64,
}

/// A list's `i`-th value, or its last.
fn value(list: &[f32], i: usize, fallback: f32) -> f64 {
    f64::from(list.get(i).or(list.last()).copied().unwrap_or(fallback))
}

impl River {
    /// Its course, sampled at most [`outline::SAMPLE_STEP`] apart, from its first point to
    /// its last.
    pub fn course(&self) -> Vec<Reach> {
        let curve: Vec<Sample> = outline::sample(&self.points, &self.sharp, false);
        let n = curve.len();
        let at = |list: &[f32], s: &Sample, fallback: f32| {
            let (a, b) = (
                value(list, s.segment, fallback),
                value(list, s.segment + 1, fallback),
            );
            a + (b - a) * s.t
        };
        let mut out: Vec<Reach> = curve
            .iter()
            .map(|s| Reach {
                p: s.p,
                surface: at(&self.surface, s, 0.0),
                half: at(&self.width, s, 4.0).max(0.0) / 2.0,
                depth: at(&self.depth, s, 1.0).max(0.0),
                dir: [0.0; 2],
                slope: 0.0,
                falls: false,
                ford: false,
                below_falls: f64::INFINITY,
            })
            .collect();
        if n < 2 {
            return out;
        }
        // It runs downhill: along the curve when its first end lies at least as high.
        let down = if out[0].surface >= out[n - 1].surface {
            1.0
        } else {
            -1.0
        };
        for k in 0..n {
            let (a, b) = if k + 1 < n { (k, k + 1) } else { (k - 1, k) };
            let (dx, dz) = (out[b].p[0] - out[a].p[0], out[b].p[1] - out[a].p[1]);
            let l = (dx * dx + dz * dz).sqrt();
            if l > 1e-9 {
                out[k].dir = [down * dx / l, down * dz / l];
                out[k].slope = (out[a].surface - out[b].surface).abs() / l;
            }
        }
        // Waterfalls: within every run of FALL_RUN along the course whose surface drops
        // more than FALL_DROP, the stretches steeper than one in two fall.
        let mut along = vec![0.0f64; n];
        for k in 1..n {
            let (dx, dz) = (out[k].p[0] - out[k - 1].p[0], out[k].p[1] - out[k - 1].p[1]);
            along[k] = along[k - 1] + (dx * dx + dz * dz).sqrt();
        }
        let mut window = vec![false; n];
        let mut j = 0;
        for k in 0..n {
            j = j.max(k);
            while j + 1 < n && along[j + 1] - along[k] <= FALL_RUN {
                j += 1;
            }
            if (out[k].surface - out[j].surface).abs() > FALL_DROP {
                for w in &mut window[k..=j] {
                    *w = true;
                }
            }
        }
        for k in 0..n - 1 {
            let l = along[k + 1] - along[k];
            let drop = (out[k].surface - out[k + 1].surface).abs();
            if window[k] && window[k + 1] && drop > 0.001 && drop > FALL_DROP / FALL_RUN * l {
                out[k].falls = true;
                out[k + 1].falls = true;
            }
        }
        // Fords: shallow stretches lie just under their level's ground, the surface easing
        // back to the river's own over FORD_EASE more depth (no step where it deepens).
        let shallow = f64::from(SHALLOW_DEPTH) + 1e-4;
        for r in out.iter_mut().filter(|r| !r.falls) {
            let w = (1.0 - (r.depth - f64::from(SHALLOW_DEPTH)) / FORD_EASE).clamp(0.0, 1.0);
            if w > 0.0 {
                let level = level_for(r.surface as f32);
                let ground = f64::from(BASE_HEIGHT + f32::from(level) * LEVEL_HEIGHT);
                r.surface += (ground - FORD_BELOW - r.surface) * w;
                r.ford = r.depth <= shallow;
            }
        }
        // Downstream from each waterfall, how far.
        let order: Vec<usize> = if down > 0.0 {
            (0..n).collect()
        } else {
            (0..n).rev().collect()
        };
        let mut run = f64::INFINITY;
        let mut last: Option<V> = None;
        for k in order {
            if let Some(q) = last {
                let (dx, dz) = (out[k].p[0] - q[0], out[k].p[1] - q[1]);
                run += (dx * dx + dz * dz).sqrt();
            }
            if out[k].falls {
                run = 0.0;
            }
            out[k].below_falls = run;
            last = Some(out[k].p);
        }
        out
    }
}

/// A stretch of a river between two control points that drops at least [`FALL_DROP`] and
/// yet does not fall: too gentle for a waterfall, too steep to read as a river.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Steep {
    /// The control points it runs between.
    pub from: usize,
    pub to: usize,
    /// How far its surface drops, and along how much of the course, metres.
    pub drop: f64,
    pub run: f64,
}

impl River {
    /// Its stretches that drop at least [`FALL_DROP`] without falling anywhere.
    pub fn steep_stretches(&self) -> Vec<Steep> {
        let curve: Vec<Sample> = outline::sample(&self.points, &self.sharp, false);
        let course = self.course();
        let mut out = Vec::new();
        for i in 0..self.points.len().saturating_sub(1) {
            let ks: Vec<usize> = (0..curve.len())
                .filter(|&k| curve[k].segment == i)
                .collect();
            let (Some(&first), Some(&last)) = (ks.first(), ks.last()) else {
                continue;
            };
            let end = (last + 1).min(curve.len() - 1);
            let run: f64 = (first..end)
                .map(|k| {
                    let (a, b) = (curve[k].p, curve[k + 1].p);
                    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
                })
                .sum();
            let drop = (value(&self.surface, i, 0.0) - value(&self.surface, i + 1, 0.0)).abs();
            let falls = (first..=end).any(|k| course.get(k).is_some_and(|r| r.falls));
            if drop >= FALL_DROP && !falls {
                out.push(Steep {
                    from: i,
                    to: i + 1,
                    drop,
                    run,
                });
            }
        }
        out
    }
}

/// The water a river makes of a cell or at a vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wet {
    /// Which river (its index).
    pub river: usize,
    /// How far from the river's middle, metres.
    pub off: f64,
    pub surface: f32,
    pub bed: f32,
    pub depth: f32,
    pub dir: [f32; 2],
    pub slope: f32,
    pub falls: bool,
    /// 0–1: white water.
    pub foam: f32,
}

/// What the map's rivers make: per cell its river's water (cells whose middle lies within
/// the river's width) and per vertex the surface and bed (vertices within a metre past
/// it), keyed by index (`z × side + x`, halo included); the later river wins where two
/// meet, the nearer middle within one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Carved {
    pub cells: BTreeMap<u32, Wet>,
    pub vertices: BTreeMap<u32, Wet>,
}

/// Lays `wet` where the course from `a` to `b` passes within `reach(half)` of points of a
/// lattice `n` per side (offset `o` from its world origin at −[`MAP_HALO`]).
fn carve_into(
    map: &mut BTreeMap<u32, Wet>,
    course: &[Reach],
    river: usize,
    n: i64,
    o: f64,
    reach: impl Fn(f64) -> f64,
) {
    let halo = f64::from(MAP_HALO);
    for k in 0..course.len().saturating_sub(1) {
        let (a, b) = (course[k], course[k + 1]);
        let r = reach(a.half.max(b.half));
        let (ax, az) = (a.p[0] + halo - o, a.p[1] + halo - o);
        let (bx, bz) = (b.p[0] + halo - o, b.p[1] + halo - o);
        let x0 = ((ax.min(bx) - r).floor() as i64).clamp(0, n - 1);
        let x1 = ((ax.max(bx) + r).ceil() as i64).clamp(0, n - 1);
        let z0 = ((az.min(bz) - r).floor() as i64).clamp(0, n - 1);
        let z1 = ((az.max(bz) + r).ceil() as i64).clamp(0, n - 1);
        let (ex, ez) = (bx - ax, bz - az);
        let len2 = ex * ex + ez * ez;
        for z in z0..=z1 {
            for x in x0..=x1 {
                let (px, pz) = (x as f64, z as f64);
                let u = if len2 > 0.0 {
                    (((px - ax) * ex + (pz - az) * ez) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (qx, qz) = (ax + ex * u - px, az + ez * u - pz);
                let d = (qx * qx + qz * qz).sqrt();
                let half = a.half + (b.half - a.half) * u;
                if d > reach(half) {
                    continue;
                }
                let key = (z * n + x) as u32;
                if map
                    .get(&key)
                    .is_some_and(|w| w.river == river && w.off <= d)
                {
                    continue;
                }
                let lerp = |p: f64, q: f64| p + (q - p) * u;
                let surface = lerp(a.surface, b.surface);
                let depth = lerp(a.depth, b.depth);
                let falls = a.falls || b.falls;
                let below = lerp(a.below_falls, b.below_falls);
                let foam = if falls {
                    0.8
                } else if below < FOAM_REACH {
                    1.0 - below / FOAM_REACH
                } else {
                    0.0
                };
                let dir = if u < 0.5 { a.dir } else { b.dir };
                map.insert(
                    key,
                    Wet {
                        river,
                        off: d,
                        surface: surface as f32,
                        bed: (surface - depth) as f32,
                        depth: depth as f32,
                        dir: [dir[0] as f32, dir[1] as f32],
                        slope: lerp(a.slope, b.slope) as f32,
                        falls,
                        foam: foam as f32,
                    },
                );
            }
        }
    }
}

/// What `rivers` make on a map of `side` cells a side (halo included). The last result
/// is kept per thread: an editor's stroke lays the same rivers again at every step (and
/// twice, for the blocks before and after it), and carving costs milliseconds.
pub fn carve(rivers: &[River], side: u32) -> Carved {
    thread_local! {
        static LAST: std::cell::RefCell<Option<(Vec<River>, u32, Carved)>> =
            const { std::cell::RefCell::new(None) };
    }
    let kept = LAST.with_borrow(|last| {
        last.as_ref()
            .filter(|(r, s, _)| *s == side && r.as_slice() == rivers)
            .map(|(_, _, carved)| carved.clone())
    });
    if let Some(carved) = kept {
        return carved;
    }
    let out = carve_anew(rivers, side);
    LAST.set(Some((rivers.to_vec(), side, out.clone())));
    out
}

fn carve_anew(rivers: &[River], side: u32) -> Carved {
    let _span = tracing::info_span!("rivers_carve").entered();
    let mut out = Carved::default();
    let n = i64::from(side);
    for (i, river) in rivers.iter().enumerate() {
        let course = river.course();
        // Cells by their middles (half a cell in), vertices by their corners.
        carve_into(&mut out.cells, &course, i, n, 0.5, |half| half);
        carve_into(&mut out.vertices, &course, i, n + 1, 0.0, |half| half + 1.0);
    }
    out
}

/// The blocks the outlines (with their lakes) and the rivers make over the base layer
/// `base` (`side` × `side` cells).
pub fn lay(outlines: &[Outline], curves: &Curves, base: &[Block], side: u32) -> Vec<Block> {
    let (mut columns, _) = outline::rasterise(outlines, &curves.lakes, base, side);
    if !curves.rivers.is_empty() {
        let carved = carve(&curves.rivers, side);
        for (&i, wet) in &carved.cells {
            let Some(cell) = columns.get_mut(i as usize) else {
                continue;
            };
            *cell = Block {
                level: level_for(wet.surface),
                kind: if wet.falls {
                    BlockKind::Deep
                } else {
                    water_kind(wet.depth)
                },
                cut: Cut::None,
                ramp: 0,
                style: cell.style,
            };
        }
    }
    columns
}

/// The water the curves give the cells, beside their levels' (D141): which cells hold a
/// lake's or a river's own water, and its surface and bed at their vertices.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FreeWater {
    /// Per cell (sparse), the lake (its index in `lakes`) whose water it holds.
    pub lake_cells: BTreeMap<u32, usize>,
    /// The lakes' surfaces and beds.
    pub lakes: Vec<(f32, f32)>,
    pub rivers: Carved,
}

impl FreeWater {
    /// The free surface and bed at vertex `v` of water held by cell `c` (indices, halo
    /// included), if that cell holds a lake's or a river's.
    pub fn at(&self, c: u32, v: u32) -> Option<(f32, f32)> {
        if self.rivers.cells.contains_key(&c) {
            let w = self.rivers.vertices.get(&v)?;
            return Some((w.surface, w.bed));
        }
        self.lake_cells.get(&c).map(|&k| self.lakes[k])
    }
}

impl Blocks {
    /// The lakes' and rivers' own water over these blocks, when the map has any.
    pub fn free_water(&self) -> Option<FreeWater> {
        let lakes: Vec<(usize, &Lake)> = self
            .outlines
            .iter()
            .enumerate()
            .filter(|(_, o)| o.kind == OutlineKind::Water)
            .filter_map(|(i, o)| self.curves.lake(&o.id).map(|l| (i, l)))
            .collect();
        if lakes.is_empty() && self.curves.rivers.is_empty() {
            return None;
        }
        let _span = tracing::info_span!("blocks_free_water").entered();
        let mut out = FreeWater::default();
        if !lakes.is_empty() {
            // A water cell is a lake's when the topmost water outline over its middle is.
            let water: Vec<Outline> = self
                .outlines
                .iter()
                .filter(|o| o.kind == OutlineKind::Water)
                .cloned()
                .collect();
            let lake_of: Vec<Option<usize>> = water
                .iter()
                .map(|o| self.curves.lakes.iter().position(|l| l.outline == o.id))
                .collect();
            out.lakes = self
                .curves
                .lakes
                .iter()
                .map(|l| (l.surface, l.bed()))
                .collect();
            for (cell, label) in outline::middles(&water, self.side) {
                let Some(k) = lake_of[usize::from(label) - 1] else {
                    continue;
                };
                if self
                    .columns
                    .get(cell as usize)
                    .is_some_and(|b| b.kind.water())
                {
                    out.lake_cells.insert(cell, k);
                }
            }
        }
        if !self.curves.rivers.is_empty() {
            out.rivers = carve(&self.curves.rivers, self.side);
        }
        Some(out)
    }

    /// What the rivers write into `water-flow.grid` (4 bytes a cell: x, z with 128 still,
    /// foam, profile), over `before` (its profiles kept); `None` when the map has no
    /// rivers.
    pub fn river_flow(&self, before: &[u8]) -> Option<Vec<u8>> {
        if self.curves.rivers.is_empty() {
            return None;
        }
        let carved = carve(&self.curves.rivers, self.side);
        Some(flow_grid(&carved, self.side, before))
    }
}

/// `water-flow.grid` with `carved`'s rivers flowing in it and every other cell still.
pub fn flow_grid(carved: &Carved, side: u32, before: &[u8]) -> Vec<u8> {
    let cells = (side * side) as usize;
    let mut out = [128u8, 128, 0, 0].repeat(cells);
    if before.len() == out.len() {
        for i in 0..cells {
            out[i * 4 + 3] = before[i * 4 + 3];
        }
    }
    for (&i, w) in &carved.cells {
        let i = i as usize;
        if i >= cells {
            continue;
        }
        let speed = if w.falls {
            1.0
        } else {
            (0.3 + w.slope * 4.0).clamp(0.3, 1.0)
        };
        let byte = |v: f32| (128.0 + v * speed * 127.0).round().clamp(1.0, 255.0) as u8;
        out[i * 4] = byte(w.dir[0]);
        out[i * 4 + 1] = byte(w.dir[1]);
        out[i * 4 + 2] = (w.foam.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    out
}

// --- Hills -----------------------------------------------------------------------------

/// A hill: a closed curve raising (or, below zero, sinking) the shape inside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hill {
    pub id: String,
    /// Control points in world metres (x, z), a closed loop.
    pub points: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sharp: Vec<usize>,
    /// How far it raises the ground inside, metres (±6, D122's range).
    pub height: f32,
    /// How far in from its curve it reaches its height, metres.
    pub falloff: f32,
}

impl Eq for Hill {}

/// The highest (and, below zero, deepest) hill, metres.
pub const HILL_RANGE: f32 = 6.0;
/// How far a hill eases out to nothing before a locked corner (water, ice, a ramp, a
/// void), metres.
pub const LOCK_FADE: f64 = 3.0;

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Blocks {
    /// What the hills add to the shape at every corner (`corners()²`, centimetres), eased
    /// out before locked corners; `None` without hills.
    pub fn hill_offsets(&self) -> Option<Vec<i32>> {
        if self.curves.hills.is_empty() {
            return None;
        }
        let _span = tracing::info_span!("blocks_hills").entered();
        let n = self.corners() as i64;
        let halo = f64::from(MAP_HALO);
        let mut sum = vec![0.0f64; (n * n) as usize];
        let mut reach: Option<(i64, i64, i64, i64)> = None;
        for hill in &self.curves.hills {
            let curve = outline::sample(&hill.points, &hill.sharp, true);
            let m = curve.len();
            if m < 3 {
                continue;
            }
            let falloff = f64::from(hill.falloff).max(0.01);
            let (mut bx0, mut bz0, mut bx1, mut bz1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for s in &curve {
                bx0 = bx0.min(s.p[0]);
                bz0 = bz0.min(s.p[1]);
                bx1 = bx1.max(s.p[0]);
                bz1 = bz1.max(s.p[1]);
            }
            let i0 = ((bx0 + halo).floor() as i64).clamp(0, n - 1);
            let i1 = ((bx1 + halo).ceil() as i64).clamp(0, n - 1);
            let j0 = ((bz0 + halo).floor() as i64).clamp(0, n - 1);
            let j1 = ((bz1 + halo).ceil() as i64).clamp(0, n - 1);
            reach = Some(match reach {
                Some((a, b, c, d)) => (a.min(i0), b.min(j0), c.max(i1), d.max(j1)),
                None => (i0, j0, i1, j1),
            });
            let w = (i1 - i0 + 1) as usize;
            let h = (j1 - j0 + 1) as usize;
            // Inside: by rows, the curve's crossings.
            let mut inside = vec![false; w * h];
            for row in 0..h {
                let z = (j0 + row as i64) as f64 - halo;
                let mut xs: Vec<f64> = Vec::new();
                for k in 0..m {
                    let (a, b) = (curve[k].p, curve[(k + 1) % m].p);
                    if (a[1] > z) != (b[1] > z) {
                        xs.push(a[0] + (z - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                    }
                }
                xs.sort_by(f64::total_cmp);
                for pair in xs.chunks_exact(2) {
                    for col in 0..w {
                        let x = (i0 + col as i64) as f64 - halo;
                        if x > pair[0] && x <= pair[1] {
                            inside[row * w + col] = true;
                        }
                    }
                }
            }
            // How far in from the curve, up to the falloff.
            let mut dist = vec![falloff; w * h];
            for k in 0..m {
                let (a, b) = (curve[k].p, curve[(k + 1) % m].p);
                let (ex, ez) = (b[0] - a[0], b[1] - a[1]);
                let len2 = ex * ex + ez * ez;
                let lo = |v: f64, base: i64, last: i64| {
                    ((v + halo - falloff).floor() as i64).clamp(base, last) - base
                };
                let hi = |v: f64, base: i64, last: i64| {
                    ((v + halo + falloff).ceil() as i64).clamp(base, last) - base
                };
                for row in lo(a[1].min(b[1]), j0, j1)..=hi(a[1].max(b[1]), j0, j1) {
                    for col in lo(a[0].min(b[0]), i0, i1)..=hi(a[0].max(b[0]), i0, i1) {
                        let idx = row as usize * w + col as usize;
                        if !inside[idx] {
                            continue;
                        }
                        let (px, pz) = (
                            (i0 + col) as f64 - halo - a[0],
                            (j0 + row) as f64 - halo - a[1],
                        );
                        let u = if len2 > 0.0 {
                            ((px * ex + pz * ez) / len2).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let (qx, qz) = (px - ex * u, pz - ez * u);
                        let d = (qx * qx + qz * qz).sqrt();
                        if d < dist[idx] {
                            dist[idx] = d;
                        }
                    }
                }
            }
            let height = f64::from(hill.height.clamp(-HILL_RANGE, HILL_RANGE)) * 100.0;
            for row in 0..h {
                for col in 0..w {
                    let idx = row * w + col;
                    if inside[idx] {
                        let k = ((j0 + row as i64) * n + i0 + col as i64) as usize;
                        sum[k] += height * smoothstep(dist[idx] / falloff);
                    }
                }
            }
        }
        // Eased out before locked corners and placed ramps' ground.
        if let Some((i0, j0, i1, j1)) = reach {
            let fade = LOCK_FADE.ceil() as i64;
            let ramps = self.ramp_ground();
            let locked = |i: i64, j: i64| {
                self.corner_locked(i as i32, j as i32)
                    || ramps
                        .as_ref()
                        .is_some_and(|g| g.at(i as i32, j as i32).is_some())
            };
            let (a0, b0) = ((i0 - fade).max(0), (j0 - fade).max(0));
            let (a1, b1) = ((i1 + fade).min(n - 1), (j1 + fade).min(n - 1));
            let mut near = BTreeMap::<(i64, i64), f64>::new();
            for j in b0..=b1 {
                for i in a0..=a1 {
                    if !locked(i, j) {
                        continue;
                    }
                    for dj in -fade..=fade {
                        for di in -fade..=fade {
                            let (x, z) = (i + di, j + dj);
                            if x < i0 || z < j0 || x > i1 || z > j1 {
                                continue;
                            }
                            let d = ((di * di + dj * dj) as f64).sqrt();
                            let e = near.entry((z, x)).or_insert(f64::INFINITY);
                            if d < *e {
                                *e = d;
                            }
                        }
                    }
                }
            }
            for (&(z, x), &d) in &near {
                sum[(z * n + x) as usize] *= smoothstep(d / LOCK_FADE);
            }
        }
        Some(sum.iter().map(|&v| v.round() as i32).collect())
    }

    /// After the curves changed from `prior`'s: the shape keeps what the brushes made and
    /// takes the hills' offsets now in place of those before (an outline or lake that
    /// changed which corners are locked eases them anew).
    pub fn settle_hills(&mut self, prior: &Blocks) {
        let before = prior.hill_offsets();
        let after = self.hill_offsets();
        if before == after {
            return;
        }
        let n = self.corners();
        let mut shape: Vec<i32> = match &self.shape {
            Some(s) if s.len() == n * n => s.iter().map(|&v| i32::from(v)).collect(),
            _ => vec![0; n * n],
        };
        for (k, v) in shape.iter_mut().enumerate() {
            let old = before
                .as_ref()
                .map_or(0, |b| b.get(k).copied().unwrap_or(0));
            let new = after.as_ref().map_or(0, |a| a.get(k).copied().unwrap_or(0));
            *v += new - old;
        }
        self.shape = if shape.iter().all(|&v| v == 0) {
            None
        } else {
            Some(
                shape
                    .into_iter()
                    .map(|v| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16)
                    .collect(),
            )
        };
    }
}

// --- The check -------------------------------------------------------------------------

/// Why the curves of a map of `size` cells (its `outlines`) cannot be laid, one message
/// each.
pub fn check(curves: &Curves, outlines: &[Outline], size: u32) -> Vec<String> {
    let mut out = Vec::new();
    let halo = MAP_HALO as f32;
    let (low, high) = (-halo, size as f32 + halo);
    let on_map = |p: &[f32; 2]| p.iter().all(|v| v.is_finite() && (low..=high).contains(v));
    let outline = |id: &str| outlines.iter().find(|o| o.id == id);
    let mut seen = std::collections::BTreeSet::new();
    for lake in &curves.lakes {
        let name = format!("the lake of outline {}", lake.outline);
        match outline(&lake.outline) {
            None => out.push(format!("{name}: no such outline")),
            Some(o) if o.kind != OutlineKind::Water => {
                out.push(format!("{name}: the outline is not water"))
            }
            _ => {}
        }
        if !seen.insert(lake.outline.as_str()) {
            out.push(format!("{name}: the outline has another lake"));
        }
        if !lake.surface.is_finite() || !(-15.0..=super::HEIGHT_MAX as f32).contains(&lake.surface)
        {
            out.push(format!(
                "{name}: its surface is off the heights a map holds"
            ));
        }
        if !lake.depth.is_finite() || lake.depth <= 0.0 || lake.depth > MAX_DEPTH {
            out.push(format!("{name}: its depth is over 0 to {MAX_DEPTH} m"));
        }
    }
    for (i, r) in curves.ramps.iter().enumerate() {
        let name = format!("ramp {i} on outline {}", r.outline);
        match outline(&r.outline) {
            None => out.push(format!("{name}: no such outline")),
            Some(o) => {
                let stretches = o.points.len() as f32;
                if !r.along.is_finite() || r.along < 0.0 || r.along >= stretches.max(1.0) {
                    out.push(format!("{name}: it lies off its outline"));
                }
            }
        }
        if !(LEAST..=MOST).contains(&r.width) || !(LEAST..=MOST).contains(&r.length) {
            out.push(format!("{name}: width and length are {LEAST} to {MOST} m"));
        }
        if r.cut > r.length {
            out.push(format!("{name}: cut deeper than it is long"));
        }
    }
    let mut ids = std::collections::BTreeSet::new();
    for river in &curves.rivers {
        let name = format!("river {}", river.id);
        if river.id.is_empty() || !ids.insert(river.id.as_str()) {
            out.push(format!("{name}: its id is missing or taken"));
        }
        if river.points.len() < 2 {
            out.push(format!("{name} needs at least 2 points"));
        }
        for (i, p) in river.points.iter().enumerate() {
            if !on_map(p) {
                out.push(format!("{name}: point {i} lies off the map"));
            }
        }
        for (field, list) in [
            ("surface", &river.surface),
            ("width", &river.width),
            ("depth", &river.depth),
        ] {
            if list.is_empty() || list.len() > river.points.len() {
                out.push(format!(
                    "{name}: {field} needs one value per point (or fewer, the last repeating)"
                ));
            }
            if !list.iter().all(|v| v.is_finite()) {
                out.push(format!("{name}: {field} is not a number"));
            }
        }
        if river
            .surface
            .iter()
            .any(|&v| !(-15.0..=super::HEIGHT_MAX as f32).contains(&v))
        {
            out.push(format!("{name}: a surface is off the heights a map holds"));
        }
        if river
            .width
            .iter()
            .any(|&v| !(RIVER_WIDTH.0..=RIVER_WIDTH.1).contains(&v))
        {
            out.push(format!(
                "{name}: a width is over {} to {} m",
                RIVER_WIDTH.0, RIVER_WIDTH.1
            ));
        }
        if river.depth.iter().any(|&v| !(v > 0.0 && v <= MAX_DEPTH)) {
            out.push(format!("{name}: a depth is over 0 to {MAX_DEPTH} m"));
        }
        for &s in &river.sharp {
            if s >= river.points.len() {
                out.push(format!("{name}: sharp point {s} does not exist"));
            }
        }
    }
    for hill in &curves.hills {
        let name = format!("hill {}", hill.id);
        if hill.id.is_empty() || !ids.insert(hill.id.as_str()) {
            out.push(format!("{name}: its id is missing or taken"));
        }
        if hill.points.len() < 3 {
            out.push(format!("{name} needs at least 3 points"));
        }
        for (i, p) in hill.points.iter().enumerate() {
            if !on_map(p) {
                out.push(format!("{name}: point {i} lies off the map"));
            }
        }
        if !hill.height.is_finite() || hill.height.abs() > HILL_RANGE {
            out.push(format!("{name}: its height is over ±{HILL_RANGE} m"));
        }
        if !hill.falloff.is_finite() || hill.falloff < 1.0 {
            out.push(format!("{name}: its falloff is under 1 m"));
        }
        for &s in &hill.sharp {
            if s >= hill.points.len() {
                out.push(format!("{name}: sharp point {s} does not exist"));
            }
        }
    }
    out
}

/// What the map check finds wrong with the ramps on outlines as they stand on `blocks`.
pub fn ramp_problems(blocks: &Blocks) -> Vec<String> {
    let mut out = Vec::new();
    for (i, r) in blocks.curves.ramps.iter().enumerate() {
        let Some(o) = blocks.outlines.iter().find(|o| o.id == r.outline) else {
            continue;
        };
        let mut others = blocks.clone();
        others.curves.ramps.remove(i);
        let cells = others.ramp_ground().map_or_else(Vec::new, |g| g.cells);
        if let Err(why) = edge_fit(blocks, r, o, &cells) {
            out.push(format!("Ramp {i} on outline {}: {why}", r.outline));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::TerrainData;
    use crate::map::blocks::DEEP_BED;

    fn circle(id: &str, cx: f32, cz: f32, r: f32, n: usize, level: u8) -> Outline {
        Outline {
            id: id.into(),
            points: (0..n)
                .map(|i| {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    [cx + r * a.cos(), cz + r * a.sin()]
                })
                .collect(),
            sharp: Vec::new(),
            level,
            kind: OutlineKind::Ground,
            settings: BTreeMap::new(),
        }
    }

    /// `blocks` changed by `change` as the editor commits it: laid again, then made.
    fn commit(blocks: &mut Blocks, change: impl FnOnce(&mut Blocks)) -> TerrainData {
        let prior = blocks.clone();
        change(blocks);
        blocks.settle_outlines(&prior);
        blocks.terrain(128)
    }

    fn vertex(t: &TerrainData, grid: &crate::map::grid::Grid, x: f32, z: f32) -> f32 {
        let n = t.vertices() as usize;
        let (vx, vz) = (
            (x.round() as i32 + MAP_HALO as i32) as usize,
            (z.round() as i32 + MAP_HALO as i32) as usize,
        );
        let i = (vz * n + vx) * 4;
        f32::from_le_bytes(grid.0[i..i + 4].try_into().unwrap())
    }

    fn height(t: &TerrainData, x: f32, z: f32) -> f32 {
        vertex(t, &t.heights, x, z)
    }

    fn water(t: &TerrainData, x: f32, z: f32) -> f32 {
        vertex(t, &t.water_heights, x, z)
    }

    fn cell(blocks: &Blocks, x: f32, z: f32) -> Block {
        let (cx, cz) = blocks.column_at(x, z);
        blocks.at(cx, cz)
    }

    const TOP: f32 = BASE_HEIGHT + 2.0 * LEVEL_HEIGHT;
    const PLAIN: f32 = BASE_HEIGHT + LEVEL_HEIGHT;

    /// A ramp on a round plateau's edge falls straight out from the curve, from the
    /// plateau to the plain, whatever the angle; moving the outline's points moves it, and
    /// a point added keeps it where it stands.
    #[test]
    fn a_ramp_on_an_outline_falls_out_from_the_curve_and_follows_it() {
        let mut blocks = Blocks::flat(128);
        let plateau = circle("p", 50.0, 64.0, 20.0, 8, 2);
        let before = commit(&mut blocks, |b| b.outlines = vec![plateau.clone()]);
        // At point 1, 45° round: falling south-east.
        let ramp = EdgeRamp {
            outline: "p".into(),
            along: 1.0,
            width: 10,
            length: 16,
            cut: 0,
            edges: Edges::Straight,
            direction: Direction::Out,
        };
        let o = &blocks.outlines[0];
        assert_eq!(edge_fit(&blocks, &ramp, o, &[]), Ok((2, 1)));
        let t = commit(&mut blocks, |b| b.curves.ramps = vec![ramp.clone()]);
        let (p, _) = blocks.outlines[0].at(1.0);
        let out = blocks.outlines[0].outward(1.0);
        let at = |s: f64| [(p[0] + out[0] * s) as f32, (p[1] + out[1] * s) as f32];
        // Down its middle: from the plateau's top to the plain, no step a wall.
        let mut previous = TOP + 0.01;
        for k in 0..=17 {
            let q = at(f64::from(k));
            let h = height(&t, q[0], q[1]);
            assert!(
                h <= previous + 0.2,
                "it climbs at {q:?}: {h} after {previous}"
            );
            assert!(previous - h < 0.9, "a step of {} at {q:?}", previous - h);
            previous = h;
        }
        let foot = at(18.0);
        assert_eq!(height(&t, foot[0], foot[1]), PLAIN);
        let middle = at(8.0);
        let h = height(&t, middle[0], middle[1]);
        assert!(h > PLAIN + 0.5 && h < TOP - 0.5, "halfway down: {h}");
        // The plateau beside it keeps its cliff.
        let (side, _) = blocks.outlines[0].at(2.0);
        let beyond = [side[0] as f32, side[1] as f32 + 3.0];
        assert_eq!(height(&t, beyond[0], beyond[1]), PLAIN);
        // The outline moved 20 m east: the ramp with it.
        let moved = commit(&mut blocks, |b| {
            b.outlines[0].points.iter_mut().for_each(|p| p[0] += 20.0)
        });
        let h = height(&moved, middle[0] + 20.0, middle[1]);
        assert!(h > PLAIN + 0.5 && h < TOP - 0.5, "moved, halfway down: {h}");
        let low = at(14.0);
        assert!(height(&t, low[0], low[1]) > PLAIN + 0.2);
        assert_eq!(
            height(&moved, low[0], low[1]),
            PLAIN,
            "gone from where it was"
        );
        // A point added before it: it keeps its place on the ground.
        let (was, _) = blocks.outlines[0].at(f64::from(blocks.curves.ramps[0].along));
        commit(&mut blocks, |b| b.outlines[0].insert(0, [99.0, 70.0]));
        let r = &blocks.curves.ramps[0];
        let (now, _) = blocks.outlines[0].at(f64::from(r.along));
        let gap = ((now[0] - was[0]).powi(2) + (now[1] - was[1]).powi(2)).sqrt();
        assert!(gap < 1.0, "it moved {gap} m");
        // Its outline back and itself removed, the ground as before.
        let back = commit(&mut blocks, |b| {
            b.outlines = vec![plateau.clone()];
            b.curves.ramps.clear();
        });
        assert_eq!(back.heights, before.heights);
    }

    /// The ground at world (`x`, `z`), bilinear between its vertices.
    fn ground(t: &TerrainData, x: f32, z: f32) -> f32 {
        let (x0, z0) = (x.floor(), z.floor());
        let (fx, fz) = (x - x0, z - z0);
        let h = |dx: f32, dz: f32| height(t, x0 + dx, z0 + dz);
        let top = h(0.0, 0.0) + (h(1.0, 0.0) - h(0.0, 0.0)) * fx;
        let bottom = h(0.0, 1.0) + (h(1.0, 1.0) - h(0.0, 1.0)) * fx;
        top + (bottom - top) * fz
    }

    /// A ramp on a round plateau runs back to its curve: across its whole ground, from the
    /// plateau out over its top, the ground only falls, so no low ground is left between
    /// the curve and the ramp (straight and natural, out of a plateau and into a hollow).
    #[test]
    fn a_ramp_on_a_round_outline_meets_its_curve() {
        let mut blocks = Blocks::flat(160);
        let ramp = |outline: &str, along: f32, width: u8, length: u8, edges, direction| EdgeRamp {
            outline: outline.into(),
            along,
            width,
            length,
            cut: 0,
            edges,
            direction,
        };
        let t = commit(&mut blocks, |b| {
            b.outlines = vec![
                circle("p", 50.0, 60.0, 20.0, 12, 2),
                circle("h", 112.0, 100.0, 22.0, 12, 0),
            ];
            b.curves.ramps = vec![
                ramp("p", 3.0, 10, 12, Edges::Natural, Direction::Out),
                ramp("p", 9.0, 8, 12, Edges::Straight, Direction::Out),
                ramp("h", 9.0, 10, 10, Edges::Natural, Direction::In),
            ];
        });
        assert!(
            ramp_problems(&blocks).is_empty(),
            "{:?}",
            ramp_problems(&blocks)
        );
        for laid in blocks.laid_ramps() {
            let f = laid.frame;
            let span = laid.span();
            // (Its outermost metre averages the spill's last centimetres with the plain.)
            let mut k = -span + 1.0;
            while k < span - 1.0 {
                let mut lowest = f32::MAX;
                let mut s = -6.0;
                while s <= 1.0 {
                    let [x, z] = f.world(s, k);
                    let h = ground(&t, x, z);
                    assert!(
                        h <= lowest + 0.05,
                        "{:?} rises again at s {s}, t {k}: {h} after {lowest}",
                        laid.ramp.fall
                    );
                    lowest = lowest.min(h);
                    s += 0.25;
                }
                k += 0.5;
            }
        }
        // Its back is raised only where the curve leaves low ground behind its top: the
        // round plateau's ramps have one, the hollow's (a concave edge for its top) none.
        let backs: Vec<f32> = blocks
            .laid_ramps()
            .iter()
            .map(|l| l.back.deepest())
            .collect();
        assert!(backs[0] > 1.0 && backs[1] > 0.3, "{backs:?}");
        assert_eq!(backs[2], 0.0);
    }

    /// Ramps on outlines refuse what they cannot stand on: too short, falling into the
    /// plateau; one falling in climbs down into a hollow.
    #[test]
    fn a_ramp_on_an_outline_needs_a_drop_and_its_length() {
        let mut blocks = Blocks::flat(128);
        commit(&mut blocks, |b| {
            b.outlines = vec![circle("p", 64.0, 64.0, 20.0, 8, 3)]
        });
        let o = blocks.outlines[0].clone();
        let ramp = EdgeRamp {
            outline: "p".into(),
            along: 0.5,
            width: 8,
            length: 12,
            cut: 0,
            edges: Edges::Natural,
            direction: Direction::Out,
        };
        assert_eq!(
            edge_fit(&blocks, &ramp, &o, &[]),
            Err("Too short: needs 16 m".into())
        );
        let long = EdgeRamp {
            length: 20,
            ..ramp.clone()
        };
        assert_eq!(edge_fit(&blocks, &long, &o, &[]), Ok((3, 1)));
        let inward = EdgeRamp {
            direction: Direction::In,
            ..long.clone()
        };
        assert!(edge_fit(&blocks, &inward, &o, &[]).is_err());
        // A hollow at level 0: a ramp falls into it.
        let mut hollow = Blocks::flat(128);
        commit(&mut hollow, |b| {
            b.outlines = vec![circle("h", 64.0, 64.0, 24.0, 8, 0)]
        });
        let h = hollow.outlines[0].clone();
        let into = EdgeRamp {
            outline: "h".into(),
            length: 12,
            ..inward
        };
        assert_eq!(edge_fit(&hollow, &into, &h, &[]), Ok((1, 0)));
        // The check finds the short one.
        blocks.curves.ramps = vec![ramp];
        assert_eq!(ramp_problems(&blocks).len(), 1);
    }

    /// A lake: its cells water (shallow or deep by its depth), its surface and bed its own,
    /// not the level's; without a lake a water outline is painted deep water.
    #[test]
    fn a_lake_takes_its_own_surface_and_depth() {
        let mut blocks = Blocks::flat(128);
        let mut pond = circle("pond", 64.0, 64.0, 12.0, 7, 1);
        pond.kind = OutlineKind::Water;
        let t = commit(&mut blocks, |b| b.outlines = vec![pond.clone()]);
        assert_eq!(cell(&blocks, 64.0, 64.0).kind, BlockKind::Deep);
        assert_eq!(water(&t, 64.0, 64.0), PLAIN - WATER_BELOW, "D141's water");
        assert_eq!(height(&t, 64.0, 64.0), PLAIN - DEEP_BED);
        // Its own surface and depth.
        let t = commit(&mut blocks, |b| {
            b.curves.lakes = vec![Lake {
                outline: "pond".into(),
                surface: 2.4,
                depth: 1.6,
            }]
        });
        assert_eq!(cell(&blocks, 64.0, 64.0).kind, BlockKind::Deep);
        assert_eq!(cell(&blocks, 64.0, 64.0).level, 1);
        assert_eq!(water(&t, 64.0, 64.0), 2.4);
        assert_eq!(water(&t, 70.0, 60.0), 2.4);
        assert!((height(&t, 64.0, 64.0) - 0.8).abs() < 1e-5);
        // Its bank is the plain's, a sheer edge; beyond it dry.
        assert_eq!(height(&t, 64.0, 40.0), PLAIN);
        assert!(water(&t, 64.0, 40.0) < -16.0);
        // Shallow when wading deep, at the level nearest a high surface.
        let t = commit(&mut blocks, |b| {
            b.curves.lakes[0] = Lake {
                outline: "pond".into(),
                surface: 5.0,
                depth: 0.4,
            }
        });
        assert_eq!(cell(&blocks, 64.0, 64.0).kind, BlockKind::Shallow);
        assert_eq!(cell(&blocks, 64.0, 64.0).level, 2);
        assert_eq!(water(&t, 64.0, 64.0), 5.0);
        assert!((height(&t, 64.0, 64.0) - 4.6).abs() < 1e-5);
        // Removed: the plain as it was.
        let t = commit(&mut blocks, |b| {
            b.outlines.clear();
            b.curves.lakes.clear();
        });
        assert_eq!(t, Blocks::flat(128).terrain(128));
    }

    fn river(points: Vec<[f32; 2]>, surface: Vec<f32>, width: f32, depth: f32) -> River {
        River {
            id: "r".into(),
            points,
            sharp: Vec::new(),
            surface,
            width: vec![width],
            depth: vec![depth],
        }
    }

    /// A river carves its channel, its surface sloping along it point to point, flowing
    /// downhill; where it drops a level in two metres it is a waterfall with foam below.
    #[test]
    fn a_river_slopes_along_its_course_and_falls_where_it_drops() {
        // A plateau (level 2) west of x = 60, the plain east of it.
        let mut blocks = Blocks::flat(128);
        let h = MAP_HALO as i32;
        for z in 0..blocks.side as i32 {
            for x in 0..60 + h {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let course = river(
            vec![
                [10.0, 64.0],
                [40.0, 64.0],
                [59.0, 64.0],
                [61.0, 64.0],
                [110.0, 64.0],
            ],
            vec![5.4, 5.0, 4.9, 2.1, 1.6],
            6.0,
            1.0,
        );
        let t = commit(&mut blocks, |b| b.curves.rivers = vec![course.clone()]);
        // Its cells water at the levels its surface lies in; the banks dry ground.
        assert!(cell(&blocks, 20.0, 64.0).kind.water());
        assert_eq!(cell(&blocks, 20.0, 64.0).level, 2);
        assert_eq!(cell(&blocks, 90.0, 64.0).level, 1);
        assert_eq!(cell(&blocks, 20.0, 70.0), Block::ground(2), "its bank");
        assert_eq!(cell(&blocks, 60.0, 64.0).kind, BlockKind::Deep, "the falls");
        // The surface slopes down along it, never up, and the bed lies under it.
        let mut previous = f32::MAX;
        for x in 10..=110 {
            let w = water(&t, x as f32, 64.0);
            assert!(
                w <= previous + 1e-4,
                "the surface rises at {x}: {w} after {previous}"
            );
            assert!(height(&t, x as f32, 64.0) < w - 0.5, "its bed at {x}");
            previous = w;
        }
        let (upper, lower) = (water(&t, 25.0, 64.0), water(&t, 85.0, 64.0));
        assert!(upper > 5.0 && upper < 5.4, "{upper}");
        assert!(lower > 1.6 && lower < 2.1, "{lower}");
        // The waterfall: the surface drops a level in two metres, white below.
        let drop = water(&t, 59.0, 64.0) - water(&t, 61.0, 64.0);
        assert!(drop > 2.5, "the falls drop {drop}");
        let side = blocks.side as usize;
        let flow = |x: f32, z: f32| {
            let (cx, cz) = blocks.column_at(x, z);
            let i = (cz as usize * side + cx as usize) * 4;
            [
                t.water_flow.0[i],
                t.water_flow.0[i + 1],
                t.water_flow.0[i + 2],
            ]
        };
        let [fx, fz, foam] = flow(30.0, 64.0);
        assert!(
            fx > 150 && fz == 128 && foam == 0,
            "it flows east: {fx}, {fz}, {foam}"
        );
        assert!(flow(62.0, 64.0)[2] > 100, "foam at the foot");
        assert_eq!(flow(20.0, 80.0), [128, 128, 0], "still off the river");
        // Taken away, the plateau and plain are back, still.
        let back = commit(&mut blocks, |b| b.curves.rivers.clear());
        assert_eq!(cell(&blocks, 20.0, 64.0), Block::ground(2));
        assert!(
            back.water_flow
                .0
                .chunks_exact(4)
                .all(|c| c[..3] == [128, 128, 0])
        );
        assert!(blocks.base.is_none());
    }

    /// A river no deeper than wading depth is a ford: shallow cells whose surface lies just
    /// under the plain's ground, its bed a wading depth under that, so the banks meet the
    /// water without a step a unit could not take.
    #[test]
    fn a_shallow_river_is_a_ford_its_banks_meeting_the_water() {
        let mut blocks = Blocks::flat(128);
        let course = river(
            vec![[0.0, 64.0], [60.0, 66.0], [127.0, 64.0]],
            vec![2.2, 2.1, 2.0],
            6.0,
            0.4,
        );
        let t = commit(&mut blocks, |b| b.curves.rivers = vec![course.clone()]);
        assert_eq!(cell(&blocks, 30.0, 65.0).kind, BlockKind::Shallow);
        assert_eq!(cell(&blocks, 30.0, 65.0).level, 1);
        let ground = PLAIN;
        let surface = water(&t, 30.0, 65.0);
        assert!(
            (surface - (ground - FORD_BELOW as f32)).abs() < 1e-3,
            "{surface}"
        );
        assert!((height(&t, 30.0, 65.0) - (surface - 0.4)).abs() < 1e-3);
        // Across it, no step between neighbouring vertices passes the steepest a unit
        // takes (90 cm), and the surface never stands over the bank.
        for z in 56..=74 {
            let (a, b) = (height(&t, 30.0, z as f32), height(&t, 30.0, z as f32 + 1.0));
            assert!((a - b).abs() < 0.9, "a step of {} at z {z}", (a - b).abs());
            assert!(water(&t, 30.0, z as f32) < ground + 1e-3);
        }
        // Deeper, the surface eases back to the river's own and the cells are deep.
        let deep = river(vec![[0.0, 64.0], [127.0, 64.0]], vec![2.25, 2.25], 6.0, 1.5);
        let t = commit(&mut blocks, |b| b.curves.rivers = vec![deep]);
        assert_eq!(cell(&blocks, 30.0, 64.0).kind, BlockKind::Deep);
        assert!((water(&t, 30.0, 64.0) - 2.25).abs() < 1e-3);
    }

    /// A waterfall is where the surface drops more than a metre within two along the
    /// course: 2.95 m over 3.4 m between two points falls; 3 m over 8 m does not, and is
    /// reported as a steep stretch.
    #[test]
    fn a_drop_within_two_metres_falls_and_a_gentler_one_is_reported() {
        let falls = |run: f32| {
            let r = river(
                vec![
                    [10.0, 64.0],
                    [40.0, 64.0],
                    [40.0 + run, 64.0],
                    [110.0, 64.0],
                ],
                vec![5.2, 5.15, 2.2, 2.1],
                6.0,
                1.2,
            );
            (r.course().iter().any(|c| c.falls), r.steep_stretches())
        };
        let (short, steep) = falls(3.4);
        assert!(short, "2.95 m over 3.4 m is a waterfall");
        assert!(steep.is_empty(), "{steep:?}");
        let (long, steep) = falls(8.0);
        assert!(!long, "3 m over 8 m is no waterfall");
        assert_eq!(steep.len(), 1, "{steep:?}");
        assert_eq!((steep[0].from, steep[0].to), (1, 2));
        assert!((steep[0].drop - 2.95).abs() < 1e-3 && (steep[0].run - 8.0).abs() < 0.2);
    }

    /// A hill raises the shape inside its curve, full height a falloff in from it, eased
    /// out before water; removing it gives back the shape the brushes made.
    #[test]
    fn a_hill_raises_the_shape_and_goes_away_cleanly() {
        let mut blocks = Blocks::flat(128);
        let n = blocks.corners();
        let h = MAP_HALO as usize;
        let corner = |x: usize, z: usize| (z + h) * n + x + h;
        // A brushed bump inside where the hill will be, and a pond at its edge.
        let mut brushed = vec![0i16; n * n];
        brushed[corner(60, 60)] = 120;
        blocks.shape = Some(brushed.clone());
        let mut pond = circle("pond", 64.0, 84.0, 5.0, 6, 1);
        pond.kind = OutlineKind::Water;
        commit(&mut blocks, |b| b.outlines = vec![pond]);
        let hill = Hill {
            id: "h".into(),
            points: circle("x", 64.0, 64.0, 20.0, 8, 1).points,
            sharp: Vec::new(),
            height: 3.0,
            falloff: 6.0,
        };
        commit(&mut blocks, |b| b.curves.hills = vec![hill.clone()]);
        let shape = blocks.shape.clone().unwrap();
        assert_eq!(shape[corner(64, 64)], 300, "full height inside");
        assert_eq!(shape[corner(60, 60)], 420, "over the brushed bump");
        assert_eq!(shape[corner(64, 40)], 0, "nothing outside");
        let edge = shape[corner(64 + 18, 64)];
        assert!(edge > 0 && edge < 150, "eased in at its edge: {edge}");
        // Nothing on the pond's locked corners, eased before them.
        assert_eq!(shape[corner(64, 84)], 0);
        let near = shape[corner(64, 77)];
        assert!(near < 300, "eased before the water: {near}");
        // Gone: the brushed shape as it was.
        commit(&mut blocks, |b| b.curves.hills.clear());
        assert_eq!(blocks.shape, Some(brushed));
        // On flat ground, nothing left at all.
        let mut flat = Blocks::flat(128);
        commit(&mut flat, |b| b.curves.hills = vec![hill]);
        assert!(flat.shape.is_some());
        commit(&mut flat, |b| b.curves.hills.clear());
        assert_eq!(flat.shape, None);
    }

    /// A brush stroke's partial apply makes the same grids as the whole one when lakes and
    /// rivers change (their own water reaches past the cells that changed).
    #[test]
    fn applying_what_changed_matches_the_whole_apply_with_curve_water() {
        let mut blocks = Blocks::flat(128);
        let mut pond = circle("pond", 40.0, 40.0, 10.0, 6, 1);
        pond.kind = OutlineKind::Water;
        let mut terrain = commit(&mut blocks, |b| {
            b.outlines = vec![pond];
            b.curves.lakes = vec![Lake {
                outline: "pond".into(),
                surface: 2.0,
                depth: 2.0,
            }];
        });
        for change in [
            Box::new(|b: &mut Blocks| b.curves.lakes[0].surface = 2.6) as Box<dyn Fn(&mut Blocks)>,
            Box::new(|b: &mut Blocks| {
                b.curves.rivers = vec![river(
                    vec![[60.0, 20.0], [90.0, 50.0], [100.0, 110.0]],
                    vec![2.5, 2.0],
                    5.0,
                    1.2,
                )]
            }),
            Box::new(|b: &mut Blocks| b.curves.rivers[0].surface = vec![2.6, 1.0]),
            Box::new(|b: &mut Blocks| b.curves.rivers.clear()),
        ] {
            let before = blocks.clone();
            change(&mut blocks);
            blocks.settle_outlines(&before);
            blocks.apply_changed(&before, &mut terrain);
            assert_eq!(terrain, blocks.terrain(128));
        }
    }

    #[test]
    fn the_check_refuses_insane_curves() {
        let mut o = circle("lake", 40.0, 40.0, 8.0, 5, 1);
        o.kind = OutlineKind::Water;
        let curves = Curves {
            lakes: vec![
                Lake {
                    outline: "lake".into(),
                    surface: 2.0,
                    depth: 0.0,
                },
                Lake {
                    outline: "nothing".into(),
                    surface: 2.0,
                    depth: 1.0,
                },
            ],
            ramps: vec![EdgeRamp {
                outline: "lake".into(),
                along: 9.0,
                width: 2,
                length: 12,
                cut: 0,
                edges: Edges::Straight,
                direction: Direction::Out,
            }],
            rivers: vec![river(vec![[10.0, 10.0], [900.0, 10.0]], vec![], 0.5, 1.0)],
            hills: vec![Hill {
                id: "h".into(),
                points: vec![[1.0, 1.0], [2.0, 2.0]],
                sharp: Vec::new(),
                height: 9.0,
                falloff: 0.5,
            }],
        };
        let problems = check(&curves, &[o], 128);
        // Depth, no outline, off the outline, width, a point off, no surface, width,
        // too few points, height, falloff.
        assert_eq!(problems.len(), 10, "{problems:#?}");
        let text = serde_json::to_string(&curves).unwrap();
        assert_eq!(serde_json::from_str::<Curves>(&text).unwrap(), curves);
        assert!(serde_json::from_str::<Curves>(r#"{"lakes": [], "seas": []}"#).is_err());
    }
}
