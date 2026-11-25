//! The block tools' hooks in the view (Raise, Level, Paint, Cut, Round over a box or a
//! stroke; Cells, Walls, Grass and Ground as brushes; Shape with its contours; Slope with
//! its note), and the block operation the pointer would do with the current tool.

use super::frame::{Frame, Pass};
use super::{BlockOp, BlockTool, Drag, State, Tool, apply, sculpt, slope};
use crate::map::Session;
use crate::theme::SOFT;
use canopy_content::map::MAP_HALO;
use egui::{Color32, Stroke as Line};
use glam::{Vec2, Vec3};

/// The block operation a click of the current tool at `point` would do (Shift held:
/// `shift`), its brush `radius` across.
pub(super) fn op(state: &State, shift: bool, radius: f32, point: Option<[f32; 2]>) -> BlockOp {
    let tool = state.tool;
    let mut op = BlockOp {
        tool,
        reverse: shift,
        kind: if tool == BlockTool::Cells {
            state.tools.cell_kind
        } else {
            state.tools.kind
        },
        ground: match tool {
            BlockTool::Walls => state.tools.wall,
            BlockTool::Grass => state.tools.grass,
            _ => state.tools.ground,
        },
        point,
        brush: state.brush || state.lasso,
        fill: state.lasso
            && !matches!(
                tool,
                BlockTool::Ramp
                    | BlockTool::Cut
                    | BlockTool::Place
                    | BlockTool::Select
                    | BlockTool::Shape
            ),
        radius,
        slope: state.tools.slope,
        sculpt: match tool {
            BlockTool::Shape => {
                let mut s = state.tools.sculpt.clone();
                if shift && s.brush == sculpt::Brush::Raise {
                    s.brush = sculpt::Brush::Lower;
                }
                Some(s)
            }
            BlockTool::Ground => Some(state.tools.ground_brush.sculpt()),
            _ => None,
        },
        ..BlockOp::new(tool, (0, 0), (0, 0))
    };
    // Slope clears old hills: whatever hill the pointer is on, whole (no width, no lasso).
    if tool == BlockTool::Slope {
        op.reverse = true;
        op.radius = 0.0;
        op.fill = false;
    }
    op
}

/// What a block tool's pointer shows with no drag under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Hover {
    /// The blocks a click would cover.
    Covers,
    /// The brush's ring only (what it lays shows as `brush_preview`).
    Ring,
}

/// A block tool: its hover, whether the map follows its drag, and a click or stroke
/// done as one [`apply`].
pub(super) struct Blocks {
    pub hover: Hover,
    /// The map shows the drag's result as it goes (cuts are clicks: no).
    pub live: bool,
}

/// Raise, Level, Paint and Round.
pub(super) const BLOCKS: Blocks = Blocks {
    hover: Hover::Covers,
    live: true,
};
/// Cut: a click at a corner.
pub(super) const CUT: Blocks = Blocks {
    hover: Hover::Covers,
    live: false,
};
/// Cells, Walls, Grass and Ground.
pub(super) const BRUSHES: Blocks = Blocks {
    hover: Hover::Ring,
    live: true,
};

/// A drag of a block operation shown as it goes: what it covers (its mirror's twin
/// follows from `pass.shown`), and a cell brush's dabs.
pub(super) fn drag_preview(
    session: &Session,
    f: &Frame,
    pass: &mut Pass,
    op: &BlockOp,
    drag: &Drag,
) {
    let Some(map) = session.map.as_ref() else {
        return;
    };
    if f.strokes {
        f.preview(map, op, SOFT);
    } else {
        f.outline(drag.from, drag.to, SOFT);
    }
    pass.shown = Some(op.clone());
    if op.tool.cellwise() {
        for q in &op.path {
            let y = crate::map::tools::ground_at(map, q[0], q[1]);
            f.ring(
                map,
                Vec3::new(q[0], y, q[1]),
                f.radius.max(0.5),
                Color32::from_white_alpha(60),
            );
        }
    }
}

impl Tool for Blocks {
    fn hover(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        op: &mut BlockOp,
        c: (i32, i32),
        p: Vec3,
    ) {
        let Some(map) = session.map.as_ref() else {
            return;
        };
        let white = Color32::from_white_alpha(200);
        if self.hover == Hover::Ring {
            f.ring(map, p, f.radius.max(0.5), white);
            return;
        }
        op.from = c;
        op.to = c;
        op.path = vec![[p.x, p.z]];
        if f.strokes {
            f.preview(map, op, white);
        } else {
            f.outline(c, c, white);
        }
        pass.shown = Some(op.clone());
    }

    fn drag(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        op: &BlockOp,
        drag: &Drag,
        _p: Vec3,
    ) {
        drag_preview(session, f, pass, op, drag);
        if self.live {
            pass.live = Some(op.clone());
        }
    }

    fn finish(&self, session: &mut Session, _f: &Frame, pass: &mut Pass, op: BlockOp, _: bool) {
        pass.edits.extend(apply(session, &op));
    }
}

/// Shape (D122): a block brush that draws the sculpted ground round it, contours every
/// half metre over the level and where a house could not stand (its ground varying by
/// more than a metre).
pub(super) struct Shape;

impl Tool for Shape {
    fn hover(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        op: &mut BlockOp,
        c: (i32, i32),
        p: Vec3,
    ) {
        BLOCKS.hover(session, f, pass, op, c, p);
    }

    fn drag(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        op: &BlockOp,
        drag: &Drag,
        p: Vec3,
    ) {
        BLOCKS.drag(session, f, pass, op, drag, p);
    }

    fn pointed(&self, session: &mut Session, f: &Frame, _pass: &mut Pass) {
        if session.blocks.tools.contours
            && let Some((_, p)) = f.column
            && let Some(map) = session.map.as_ref()
        {
            contours(f, map, p, session.blocks.tools.shape_radius);
        }
    }

    fn finish(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        op: BlockOp,
        grabbed: bool,
    ) {
        BLOCKS.finish(session, f, pass, op, grabbed);
    }
}

/// Slope (D128, D157): clears an old hill whole; it says what the stroke under way (or
/// under the pointer) would do.
pub(super) struct Slope;

impl Tool for Slope {
    fn hover(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        op: &mut BlockOp,
        c: (i32, i32),
        p: Vec3,
    ) {
        BLOCKS.hover(session, f, pass, op, c, p);
    }

    fn drag(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        op: &BlockOp,
        drag: &Drag,
        p: Vec3,
    ) {
        BLOCKS.drag(session, f, pass, op, drag, p);
    }

    fn pointed(&self, session: &mut Session, f: &Frame, pass: &mut Pass) {
        session.blocks.tools.slope_note = pass.shown.as_ref().and_then(|o| {
            let mut trial = f.blocks.clone();
            slope::stroke(&mut trial, o).note
        });
    }

    fn finish(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        op: BlockOp,
        grabbed: bool,
    ) {
        BLOCKS.finish(session, f, pass, op, grabbed);
    }
}

/// The sculpted ground round `p`, within the brush's `radius` and a margin: where a
/// house (8 cells on the building lattice) could not stand, and the contours.
fn contours(f: &Frame, map: &canopy_content::map::UtcMap, p: Vec3, radius: f32) {
    let blocks = f.blocks;
    let Some(cm) = blocks.shape.as_ref() else {
        return;
    };
    let reach = radius.max(1.0) + 24.0;
    let halo = MAP_HALO as f32;
    let last = blocks.side as i32;
    let (x0, z0) = (
        ((p.x - reach + halo).floor() as i32).clamp(0, last),
        ((p.z - reach + halo).floor() as i32).clamp(0, last),
    );
    let (x1, z1) = (
        ((p.x + reach + halo).ceil() as i32).clamp(0, last),
        ((p.z + reach + halo).ceil() as i32).clamp(0, last),
    );
    let corners = blocks.corners();
    let lift = |vx: i32, vz: i32| {
        canopy_content::map::shape::bilinear_cm(cm, corners, i64::from(vx), i64::from(vz)) as f32
            / 100.0
    };
    let world = |vx: f32, vz: f32| {
        let (x, z) = (vx - halo, vz - halo);
        Vec3::new(x, crate::map::tools::ground_at(map, x, z) + 0.06, z)
    };
    let fade = |at: Vec3| (1.0 - Vec2::new(at.x - p.x, at.z - p.z).length() / reach).max(0.0);
    let lattice = |c: i32| c - c.rem_euclid(4);
    let mut lz = lattice(z0);
    while lz + 4 <= z1 {
        let mut lx = lattice(x0);
        while lx + 4 <= x1 {
            let (mut lo, mut hi) = (i32::MAX, i32::MIN);
            for vz in lz - 2..lz + 6 {
                for vx in lx - 2..lx + 6 {
                    let v = canopy_content::map::shape::bilinear_cm(
                        cm,
                        corners,
                        i64::from(vx),
                        i64::from(vz),
                    );
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            if hi - lo > canopy_content::map::shape::MAX_SHAPE_RELIEF_CM {
                let (ax, az, bx, bz) = (
                    lx as f32 - 0.5,
                    lz as f32 - 0.5,
                    lx as f32 + 3.5,
                    lz as f32 + 3.5,
                );
                let quad = [world(ax, az), world(bx, az), world(bx, bz), world(ax, bz)];
                let alpha = fade(quad[0]);
                let points: Vec<_> = quad.iter().filter_map(|&q| f.project(q)).collect();
                if points.len() == 4 && alpha > 0.0 {
                    f.painter.add(egui::Shape::convex_polygon(
                        points,
                        Color32::from_rgba_unmultiplied(230, 80, 70, (70.0 * alpha) as u8),
                        Line::NONE,
                    ));
                }
            }
            lx += 4;
        }
        lz += 4;
    }
    // Contours of the sculpt (marching squares over the cells).
    const STEP: f32 = 0.5;
    for vz in z0..z1 {
        for vx in x0..x1 {
            let h = [
                lift(vx, vz),
                lift(vx + 1, vz),
                lift(vx + 1, vz + 1),
                lift(vx, vz + 1),
            ];
            let (lo, hi) = (
                h.iter().copied().fold(f32::MAX, f32::min),
                h.iter().copied().fold(f32::MIN, f32::max),
            );
            if hi - lo < 1e-3 {
                continue;
            }
            let corner = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
            let mut k = (lo / STEP).ceil();
            while k * STEP <= hi {
                let level = k * STEP;
                k += 1.0;
                if level.abs() < 1e-3 {
                    continue;
                }
                let mut cut = Vec::new();
                for e in 0..4 {
                    let (a, c) = (h[e], h[(e + 1) % 4]);
                    if (a < level) != (c < level) {
                        let t = (level - a) / (c - a);
                        let (pa, pc) = (corner[e], corner[(e + 1) % 4]);
                        cut.push(world(
                            vx as f32 + pa.0 + (pc.0 - pa.0) * t,
                            vz as f32 + pa.1 + (pc.1 - pa.1) * t,
                        ));
                    }
                }
                for pair in cut.chunks_exact(2) {
                    let alpha = fade(pair[0]);
                    if let (Some(a), Some(b)) = (f.project(pair[0]), f.project(pair[1]))
                        && alpha > 0.0
                    {
                        // Pale blue over the level, deeper blue under it; every second
                        // metre stronger.
                        let strong = (level / 2.0).fract().abs() < 1e-3;
                        let (r, g) = if level > 0.0 { (150, 210) } else { (70, 130) };
                        let color = Color32::from_rgba_unmultiplied(
                            r,
                            g,
                            255,
                            ((if strong { 220.0 } else { 120.0 }) * alpha) as u8,
                        );
                        f.painter.line_segment([a, b], Line::new(1.0, color));
                    }
                }
            }
        }
    }
}
