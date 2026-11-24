//! Ramps on outlines: placed ramps (D160) standing on an outline's edge at any angle,
//! kept at their place along the curve.

use crate::map::MAP_HALO;
use crate::map::blocks::{BlockKind, Blocks};
use crate::map::outline::{self, Outline, V};
use crate::map::ramp::{self, Edges, Fall, Frame, LEAST, MOST, Ramp};
use serde::{Deserialize, Serialize};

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
