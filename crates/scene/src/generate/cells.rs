//! What each cell of a map's blocks is for the generator ([`Cells`]: its kind, the
//! outlines' stretches, the drawn curves and waterfalls) and the heights it samples
//! ([`Heights`]).

use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{BlockKind, Blocks};
use glam::Vec2;

/// What each cell is.
pub(crate) struct Cells {
    pub(super) span: usize,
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
    pub(super) fn at(&self, wx: f32, wz: f32) -> Option<usize> {
        let halo = MAP_HALO as f32;
        let (x, z) = ((wx + halo).floor(), (wz + halo).floor());
        let span = self.span as f32;
        (x >= 0.0 && z >= 0.0 && x < span && z < span).then(|| z as usize * self.span + x as usize)
    }

    /// Whether vertex (`vx`, `vz`) is a corner of a ramp cell.
    pub(super) fn by_ramp(&self, vx: usize, vz: usize) -> bool {
        self.by(vx, vz, |k| k == BlockKind::Ramp)
    }

    /// Whether vertex (`vx`, `vz`) is a corner of a ramp or a slope cell (D128): the walls
    /// beside them fall with them.
    pub(super) fn by_sloped(&self, vx: usize, vz: usize) -> bool {
        self.by(vx, vz, BlockKind::sloped)
    }

    pub(crate) fn by(&self, vx: usize, vz: usize, kind: impl Fn(BlockKind) -> bool) -> bool {
        let span = self.span;
        (vz.saturating_sub(1)..=vz.min(span - 1)).any(|z| {
            (vx.saturating_sub(1)..=vx.min(span - 1)).any(|x| kind(self.kind[z * span + x]))
        })
    }

    /// Whether cell (`x`, `z`) is a slope's (D128): no wall stands on it.
    pub(super) fn slope(&self, x: usize, z: usize) -> bool {
        x < self.span && z < self.span && self.kind[z * self.span + x] == BlockKind::Slope
    }
}

/// The map's heights, sampled.
pub(super) struct Heights<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) side: usize,
}

impl Heights<'_> {
    pub(super) fn vertex(&self, x: usize, z: usize) -> f32 {
        let i = (z.min(self.side - 1) * self.side + x.min(self.side - 1)) * 4;
        f32::from_le_bytes([
            self.bytes[i],
            self.bytes[i + 1],
            self.bytes[i + 2],
            self.bytes[i + 3],
        ])
    }

    pub(super) fn at(&self, wx: f32, wz: f32) -> f32 {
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
