//! What the block view knows in one frame ([`Frame`]: the pane, its projection, the
//! pointer over the blocks, the map's documents) and what the tools hand back to it
//! ([`Pass`]), with the drawing every tool shares: rings and boxes on the ground, model
//! boxes, a block operation's preview.

use super::{Action, BlockOp, Symmetry, area, footprint, layout, mesh, picking, slope};
use crate::map::Session;
use crate::map::view::{Docs, pick, project};
use crate::tabs::Edit;
use canopy_content::map::blocks::Blocks;
use canopy_content::map::{MAP_HALO, UtcMap};
use egui::{Color32, Pos2, Rect, Stroke as Line};
use glam::{Mat4, Vec2, Vec3};

/// The view in one frame, as the tools see it.
pub struct Frame<'a> {
    pub painter: egui::Painter,
    pub view_projection: Mat4,
    pub eye: Vec3,
    /// The pane worked in.
    pub rect: Rect,
    /// Layout's plan when the pane worked in shows its sheet: the tools pick through it.
    pub plan: Option<layout::Plan>,
    /// The mode is Layout (its sheet in one pane at least).
    pub layout_mode: bool,
    /// Layout's split view: the other pane and its projection.
    pub other: Option<(Rect, Mat4)>,
    pub blocks: &'a Blocks,
    /// The block column under the pointer and the ground point there.
    pub column: Option<((i32, i32), Vec3)>,
    /// The pointer's ray, and where it is on screen.
    pub ray: Option<picking::Ray>,
    pub pointer: Option<Pos2>,
    pub shift: bool,
    pub input: &'a egui::InputState,
    pub response: &'a egui::Response,
    pub content: Option<&'a canopy_content::Content>,
    pub docs: Option<&'a Docs>,
    /// The simulation's terrain, for tools that check what they put down ([`super::ToolSpec::checks`]).
    pub terrain: Option<&'a canopy_sim::terrain::Terrain>,
    /// The view shows the dressed world (Generated or Split).
    pub dressed: bool,
    /// The tool works along a stroke, and its brush's radius.
    pub strokes: bool,
    pub radius: f32,
    pub symmetry: Symmetry,
    pub map_size: u32,
    /// A text field takes the keys.
    pub typing: bool,
}

/// What the tools hand back to the view in one frame.
#[derive(Default)]
pub struct Pass {
    pub edits: Vec<Edit>,
    /// The block operation the pointer would do or is doing (its mirror's twin is shown).
    pub shown: Option<BlockOp>,
    /// The drag the map follows as it goes.
    pub live: Option<BlockOp>,
    /// How far Q or E turn what Select holds (done once the view is drawn).
    pub turn: Option<f64>,
    /// The turn a base being placed shows.
    pub shown_turn: Option<canopy_content::map::bases::Turn>,
    /// The Patch tool's stroke under way, as it will be.
    pub patch: Option<super::patch::Shown>,
    /// The Detail brush's stroke under way: its path, the pointer, whether it erases.
    pub stroke: Option<(Vec<[f32; 2]>, [f32; 2], bool)>,
}

impl Frame<'_> {
    pub fn project(&self, q: Vec3) -> Option<Pos2> {
        project(self.view_projection, self.rect, q)
    }

    /// The ground under screen point `o`: down through the plan in Layout, from the eye
    /// in 3D.
    pub fn pick_at(&self, session: &Session, o: Pos2) -> Option<Vec3> {
        match self.plan {
            Some(plan) => session.map.as_ref().map(|m| plan.ground(m, self.rect, o)),
            None => pick(session, self.view_projection, self.eye, self.rect, o),
        }
    }

    /// The pointer's ray through screen point `o`.
    pub fn ray_at(&self, o: Pos2) -> picking::Ray {
        match self.plan {
            Some(plan) => plan.ray(self.rect, o),
            None => picking::Ray::through(self.view_projection, self.eye, self.rect, o),
        }
    }

    /// The pointer is over the map and no text field takes the keys.
    pub fn keys(&self) -> bool {
        self.response.hovered() && !self.typing
    }

    pub fn screen(&self, pointer: Pos2) -> picking::Screen {
        picking::Screen {
            view_projection: self.view_projection,
            rect: self.rect,
            pointer,
        }
    }

    /// A ring on the ground around `at`, `r` cells across.
    pub fn ring(&self, map: &UtcMap, at: Vec3, r: f32, color: Color32) {
        let points: Vec<_> = (0..=32)
            .filter_map(|k| {
                let a = k as f32 / 32.0 * std::f32::consts::TAU;
                let p = Vec2::new(at.x, at.z) + Vec2::from_angle(a) * r;
                let y = crate::map::tools::ground_at(map, p.x, p.y) + 0.1;
                self.project(Vec3::new(p.x, y, p.y))
            })
            .collect();
        if points.len() > 2 {
            self.painter
                .add(egui::Shape::line(points, Line::new(1.5, color)));
        }
    }

    /// A box of blocks' top outline.
    pub fn outline(&self, (x, z): (i32, i32), (x2, z2): (i32, i32), color: Color32) {
        let halo = MAP_HALO as f32;
        let (x0, x1) = (x.min(x2), x.max(x2) + 1);
        let (z0, z1) = (z.min(z2), z.max(z2) + 1);
        let y = area((x, z), (x2, z2))
            .map(|(cx, cz)| mesh::top(self.blocks.at(cx, cz)))
            .fold(f32::MIN, f32::max)
            + 0.05;
        let corners = [(x0, z0), (x1, z0), (x1, z1), (x0, z1), (x0, z0)];
        let points: Vec<_> = corners
            .iter()
            .filter_map(|&(cx, cz)| self.project(Vec3::new(cx as f32 - halo, y, cz as f32 - halo)))
            .collect();
        if points.len() == 5 {
            self.painter
                .add(egui::Shape::line(points, Line::new(2.0, color)));
        }
    }

    /// A model box's edges.
    pub fn wire(&self, b: &picking::Bounds, color: Color32) {
        let corners = b.corners().map(|c| self.project(c));
        const EDGES: [(usize, usize); 12] = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        for (a, b) in EDGES {
            if let (Some(a), Some(b)) = (corners[a], corners[b]) {
                self.painter.line_segment([a, b], Line::new(1.5, color));
            }
        }
    }

    /// A footprint `w` × `h` cells round (`x`, `z`), on the ground.
    pub fn ground_rect(&self, map: &UtcMap, x: f32, z: f32, w: f32, h: f32, color: Color32) {
        let (hw, hh) = (w / 2.0, h / 2.0);
        let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh), (-hw, -hh)];
        let mut points = Vec::new();
        for pair in corners.windows(2) {
            for k in 0..8 {
                let t = k as f32 / 8.0;
                let px = x + pair[0].0 + (pair[1].0 - pair[0].0) * t;
                let pz = z + pair[0].1 + (pair[1].1 - pair[0].1) * t;
                let y = crate::map::tools::ground_at(map, px, pz) + 0.15;
                points.extend(self.project(Vec3::new(px, y, pz)));
            }
        }
        points.extend(points.first().copied());
        self.painter
            .add(egui::Shape::line(points, Line::new(2.0, color)));
    }

    /// What block operation `op` covers: the brush on the surface for Shape and Ground,
    /// a box's outline, or a brush's or lasso's blocks by the edges round them.
    pub fn preview(&self, map: &UtcMap, op: &BlockOp, color: Color32) {
        let area = &op.area;
        let brush = match &op.action {
            Action::Shape { sculpt } => Some((sculpt, area.radius.max(1.0))),
            Action::Ground { brush, .. } => Some((brush, area.radius.max(0.25))),
            _ => None,
        };
        if let Some((brush, reach)) = brush.filter(|_| !area.fill) {
            // The brush on the surface, in gold: its reach, and where it starts to fade.
            let color = Color32::from_rgba_unmultiplied(255, 214, 120, color.a());
            if let Some(q) = area.path.last() {
                let at = Vec3::new(q[0], 0.0, q[1]);
                self.ring(map, at, reach, color);
                let falloff = brush.falloff;
                if falloff > 0.05 && falloff < 0.95 {
                    self.ring(map, at, reach * (1.0 - falloff), color.gamma_multiply(0.55));
                }
                let y = crate::map::tools::ground_at(map, q[0], q[1]);
                if let (Some(a), Some(b)) = (
                    self.project(Vec3::new(q[0], y, q[1])),
                    self.project(Vec3::new(q[0], y + 1.5, q[1])),
                ) {
                    self.painter.line_segment([a, b], Line::new(1.5, color));
                }
            }
            return;
        }
        if op.tool().cellwise() {
            return;
        }
        if let Action::Slope { clear: true, .. } = op.action {
            slope::highlight(
                &self.painter,
                &|q| self.project(q),
                &|x, z| crate::map::tools::ground_at(map, x, z),
                self.blocks,
                op,
            );
            return;
        }
        if !op.tool().strokes(area.brush) || area.path.is_empty() {
            self.outline(area.from, area.to, color);
            return;
        }
        let cells: std::collections::BTreeSet<(i32, i32)> =
            footprint(self.blocks, op).into_iter().collect();
        let halo = MAP_HALO as f32;
        for &(x, z) in &cells {
            let y = mesh::top(self.blocks.at(x, z)) + 0.05;
            let at =
                |cx: i32, cz: i32| self.project(Vec3::new(cx as f32 - halo, y, cz as f32 - halo));
            for ((dx, dz), a, c) in [
                ((0, -1), (x, z), (x + 1, z)),
                ((1, 0), (x + 1, z), (x + 1, z + 1)),
                ((0, 1), (x, z + 1), (x + 1, z + 1)),
                ((-1, 0), (x, z), (x, z + 1)),
            ] {
                if cells.contains(&(x + dx, z + dz)) {
                    continue;
                }
                if let (Some(p), Some(q)) = (at(a.0, a.1), at(c.0, c.1)) {
                    self.painter.line_segment([p, q], Line::new(2.0, color));
                }
            }
        }
    }

    /// The brush's ring at the mirror's twin of the pointer (Detail, Scatter).
    pub fn mirrored_ring(&self, map: &UtcMap) {
        if self.symmetry == Symmetry::None {
            return;
        }
        if let Some((_, p)) = self.column {
            let q = self.symmetry.point([p.x, p.z], self.map_size);
            self.ring(
                map,
                Vec3::new(q[0], 0.0, q[1]),
                self.radius.max(0.15),
                Color32::from_rgba_unmultiplied(255, 214, 120, 110),
            );
        }
    }

    /// Why something may not stand, beside the pointer.
    pub fn reason(&self, at: Pos2, why: &str) {
        super::reason(&self.painter, at, why);
    }
}
