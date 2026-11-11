//! The block editor's Ramp tool (D160): every ramp is one object of the map
//! (`canopy_content::map::ramp`). The tool holds a ramp's size, cut and edges; under the
//! pointer it locks onto the nearest spot on a cliff's edge where one fits, falling
//! straight out from it, and shows the ground it would make (red with the reason where
//! nothing fits). A click lays it, Shift-click takes the ramp under the pointer away.
//! Select picks a ramp by its ground; the panel changes it, each change one undo step
//! that makes its ground again.

use super::Symmetry;
use canopy_content::map::blocks::Blocks;
use canopy_content::map::ramp::{self, Fall, Laid, MIDDLE, Ramp, Refusal, Stamp};
use egui::{Color32, Pos2, Shape, Stroke};
use glam::Vec3;

/// How far from the pointer a ramp's middle may lie for the tool to lock onto it, cells.
pub const REACH: f32 = 14.0;

/// Where the tool's ramp goes near world point `pointer`, and whether it fits there:
/// `None` with no cliff's edge near.
pub fn locate(blocks: &Blocks, pointer: [f32; 2], stamp: Stamp) -> Option<ramp::Located> {
    ramp::locate(blocks, pointer, stamp, REACH, &ramp::occupied(blocks, None))
}

/// The ramp in the mirror: its spot mirrored, falling the mirrored way.
pub fn mirrored(r: &Ramp, symmetry: Symmetry, size: u32) -> Ramp {
    let p = symmetry.point([r.x as f32, r.z as f32], size);
    let (dx, dz) = r.fall.vector();
    let (mx, mz) = match symmetry {
        Symmetry::None => (dx, dz),
        Symmetry::Point => (-dx, -dz),
        Symmetry::MirrorX => (-dx, dz),
        Symmetry::MirrorZ => (dx, -dz),
    };
    Ramp {
        x: p[0].round() as i32,
        z: p[1].round() as i32,
        fall: Fall::of(mx, mz).unwrap_or(r.fall),
        ..*r
    }
}

/// The ramps after laying `ramp` (and its twin in the mirror, where it fits too).
pub fn laid(blocks: &Blocks, ramp: Ramp, symmetry: Symmetry, size: u32) -> Vec<Ramp> {
    let mut ramps = blocks.ramps.clone();
    ramps.push(ramp);
    if symmetry != Symmetry::None {
        let twin = mirrored(&ramp, symmetry, size);
        if twin != ramp {
            let mut with = blocks.clone();
            with.ramps = ramps.clone();
            if ramp::fit(&with, &twin, &ramp::occupied(&with, None)).is_ok() {
                ramps.push(twin);
            }
        }
    }
    ramps
}

/// The ramps after `index` takes `stamp`'s size, cut and edges, or why it cannot. A
/// width of the other parity moves its middle half a block along the edge (either way,
/// where it fits), so its ends stay on the block lattice.
pub fn changed(blocks: &Blocks, index: usize, stamp: Stamp) -> Result<Vec<Ramp>, Refusal> {
    let old = *blocks
        .ramps
        .get(index)
        .ok_or_else(|| "No such ramp".to_string())?;
    let new = old.with(stamp);
    let others = ramp::occupied(blocks, Some(index));
    let shifted = |sign: f32| {
        let f = new.frame();
        let p = f.world(0.0, sign * f.block / 2.0);
        Ramp {
            x: p[0].round() as i32,
            z: p[1].round() as i32,
            ..new
        }
    };
    let tries = if (stamp.width % 2) == (old.width % 2) {
        vec![new]
    } else {
        vec![shifted(1.0), shifted(-1.0)]
    };
    let mut why = None;
    for candidate in tries {
        match ramp::fit(blocks, &candidate, &others) {
            Ok(_) => {
                let mut ramps = blocks.ramps.clone();
                ramps[index] = candidate;
                return Ok(ramps);
            }
            Err(e) => {
                why.get_or_insert(e);
            }
        }
    }
    Err(why.unwrap_or_default())
}

const GOLD: (u8, u8, u8) = (255, 214, 120);
const RED: (u8, u8, u8) = (240, 90, 80);

fn tint((r, g, b): (u8, u8, u8), alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// How [`draw`] shows a ramp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Where the tool would lay it: the ground it would make, in gold.
    Fits,
    /// Where it does not fit: its outline in red on the ground as it is.
    Refused,
    /// A ramp of the map, selected: its outline in gold on its own ground.
    Selected,
}

/// Draws `ramp` on the view: where it fits, the ground it would make on `blocks`, cell by
/// cell (its middle stronger than its spill) with its outline and the way it falls;
/// otherwise its outline on the ground as it is. `ground` is the map's ground at a world
/// point.
pub fn draw(
    painter: &egui::Painter,
    to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
    ground: &dyn Fn(f32, f32) -> f32,
    blocks: &Blocks,
    ramp: &Ramp,
    mode: Mode,
) {
    let laid = ramp.laid(blocks);
    let f = laid.frame;
    let fits = mode == Mode::Fits;
    let fill = fits;
    let color = if mode == Mode::Refused { RED } else { GOLD };
    // The ground it makes at world point (`x`, `z`).
    let height = |x: f32, z: f32| {
        let base = ground(x, z);
        if !fits {
            return base;
        }
        let (s, t) = f.st(x, z);
        match laid.height(s, t) {
            Some((h, true)) => h,
            Some((h, false)) => h.max(base),
            None => base,
        }
    };
    let at = |p: [f32; 2]| to_screen(Vec3::new(p[0], height(p[0], p[1]) + 0.08, p[1]));
    if fill {
        let [x0, z0, x1, z1] = laid.bounds();
        for z in z0.floor() as i32..z1.ceil() as i32 {
            for x in x0.floor() as i32..x1.ceil() as i32 {
                let (s, t) = f.st(x as f32 + 0.5, z as f32 + 0.5);
                let made = laid.cell(s, t);
                if made == 0 {
                    continue;
                }
                let corners = [(0, 0), (1, 0), (1, 1), (0, 1)]
                    .map(|(u, v)| at([(x + u) as f32, (z + v) as f32]));
                if let [Some(a), Some(b), Some(c), Some(d)] = corners {
                    let alpha = if made == MIDDLE { 70 } else { 38 };
                    painter.add(Shape::convex_polygon(
                        vec![a, b, c, d],
                        tint(color, alpha),
                        Stroke::NONE,
                    ));
                }
            }
        }
    }
    let line = |points: Vec<[f32; 2]>, width: f32, alpha: u8| {
        let points: Vec<Pos2> = points.into_iter().filter_map(at).collect();
        if points.len() > 1 {
            painter.add(Shape::line(points, Stroke::new(width, tint(color, alpha))));
        }
    };
    // Its middle's outline, a cell's step at a time so it follows the ground.
    let along = |from: [f32; 2], to: [f32; 2]| {
        let n = ((to[0] - from[0]).abs().max((to[1] - from[1]).abs()).ceil() as usize).max(1);
        (0..=n)
            .map(|k| {
                let u = k as f32 / n as f32;
                [
                    from[0] + (to[0] - from[0]) * u,
                    from[1] + (to[1] - from[1]) * u,
                ]
            })
            .collect::<Vec<_>>()
    };
    let corners = [
        f.world(-f.cut, -f.half),
        f.world(f.front(), -f.half),
        f.world(f.front(), f.half),
        f.world(-f.cut, f.half),
    ];
    let mut outline = Vec::new();
    for k in 0..4 {
        outline.extend(along(corners[k], corners[(k + 1) % 4]));
    }
    line(outline, 2.0, 230);
    // The natural foot: one line from the cliff round the front and back.
    if laid.spread > 0.0 {
        foot(&laid, &line);
    }
    // The way it falls.
    if mode != Mode::Refused {
        let (from, to) = (f.world(-f.cut, 0.0), f.world(f.front(), 0.0));
        let lift = |p: [f32; 2], s: f32| Vec3::new(p[0], laid.plane(s) + 0.5, p[1]);
        let a = 0.2 * (f.front() + f.cut);
        let b = 0.8 * (f.front() + f.cut);
        let p = |u: f32| {
            [
                from[0] + (to[0] - from[0]) * u / (f.front() + f.cut),
                from[1] + (to[1] - from[1]) * u / (f.front() + f.cut),
            ]
        };
        if let (Some(p), Some(q)) = (
            to_screen(lift(p(a), a - f.cut)),
            to_screen(lift(p(b), b - f.cut)),
        ) {
            painter.arrow(p, q - p, Stroke::new(2.5, tint(color, 255)));
        }
    }
}

/// A natural ramp's foot on the ground: from the cliff on one side round its front to the
/// cliff on the other.
fn foot(laid: &Laid, line: &dyn Fn(Vec<[f32; 2]>, f32, u8)) {
    let f = laid.frame;
    let front = f.front();
    let steps = 24;
    let side = |sign: f32| {
        (0..=steps)
            .map(|k| {
                let s = front * k as f32 / steps as f32;
                f.world(s, sign * (f.half + laid.reach(s)))
            })
            .collect::<Vec<_>>()
    };
    let mut points = side(-1.0);
    let mut other = side(1.0);
    other.reverse();
    points.extend(other);
    line(points, 1.5, 180);
}

/// The ramp the panel and Select show: index `index` of the map's.
pub fn outline(
    painter: &egui::Painter,
    to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
    ground: &dyn Fn(f32, f32) -> f32,
    blocks: &Blocks,
    index: usize,
) {
    if let Some(r) = blocks.ramps.get(index) {
        draw(painter, to_screen, ground, blocks, r, Mode::Selected);
        let laid = r.laid(blocks);
        let f = laid.frame;
        let middle = f.world((f.front() - f.cut) / 2.0, 0.0);
        if let Some(p) = to_screen(Vec3::new(
            middle[0],
            ground(middle[0], middle[1]) + 0.3,
            middle[1],
        )) {
            painter.circle_stroke(p, 5.0, Stroke::new(2.0, tint(GOLD, 255)));
        }
    }
}

/// A number stepped a whole block at a time: `−`, the value, `+`, its name. The new
/// value when a button was pressed.
fn stepper(
    ui: &mut egui::Ui,
    value: u8,
    range: std::ops::RangeInclusive<u8>,
    name: &str,
) -> Option<u8> {
    use crate::theme::*;
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        if ui
            .add_enabled(value > *range.start(), egui::Button::new("−"))
            .on_hover_text(format!("{name} −1"))
            .clicked()
        {
            out = Some(value - 1);
        }
        ui.label(
            egui::RichText::new(value.to_string())
                .monospace()
                .size(12.0)
                .color(TEXT),
        );
        if ui
            .add_enabled(value < *range.end(), egui::Button::new("+"))
            .on_hover_text(format!("{name} +1"))
            .clicked()
        {
            out = Some(value + 1);
        }
        ui.label(egui::RichText::new(name).size(11.5).color(MUTED));
    });
    out
}

/// Select's panel for the map's ramp `index` (D160): which way it falls and what it
/// climbs, its width, length, cut and edges (each change one undo step that makes its
/// ground again, or the reason it cannot), and Delete.
pub fn panel(
    ui: &mut egui::Ui,
    session: &mut crate::map::Session,
    index: usize,
    edits: &mut Vec<crate::tabs::Edit>,
) {
    use crate::theme::*;
    let Some(blocks) = super::blocks_of(session) else {
        return;
    };
    let Some(r) = blocks.ramps.get(index).copied() else {
        return;
    };
    super::strip::heading(ui, "Select", "Ramp");
    let laid = r.laid(&blocks);
    let levels = laid.top.saturating_sub(laid.bottom);
    ui.label(
        egui::RichText::new(format!(
            "Falls {} · climbs {levels} level{}",
            r.fall.name(),
            if levels == 1 { "" } else { "s" }
        ))
        .size(11.5)
        .color(MUTED),
    );
    let section = |ui: &mut egui::Ui, title: &str| {
        ui.add_space(12.0);
        ui.label(crate::widgets::eyebrow(title));
        ui.add_space(4.0);
    };
    let mut stamp = r.stamp();
    section(ui, "Size");
    if let Some(v) = stepper(ui, stamp.width, 1..=ramp::MOST, "blocks wide") {
        stamp.width = v;
    }
    if let Some(v) = stepper(ui, stamp.length, 1..=ramp::MOST, "blocks long") {
        stamp.length = v;
        stamp.cut = stamp.cut.min(v);
    }
    if let Some(v) = stepper(ui, stamp.cut, 0..=stamp.length, "blocks cut in") {
        stamp.cut = v;
    }
    section(ui, "Edges");
    if let Some(edges) = super::strip::edges_choice(ui, stamp.edges) {
        stamp.edges = edges;
    }
    if stamp != r.stamp() {
        match super::change_ramp(session, index, stamp) {
            Ok(edit) => {
                edits.extend(edit);
                session.blocks.ramp_refused = None;
            }
            Err(why) => session.blocks.ramp_refused = Some(why),
        }
    }
    if let Some(why) = &session.blocks.ramp_refused {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(why)
                .size(11.5)
                .color(Color32::from_rgb(RED.0, RED.1, RED.2)),
        );
    }
    ui.add_space(10.0);
    if ui
        .button("Delete")
        .on_hover_text("Remove it (Delete)")
        .clicked()
    {
        edits.extend(super::remove_ramp(session, index));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::map::blocks::Block;
    use canopy_content::map::ramp::Edges;

    fn cliff() -> Blocks {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 0..30 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        blocks
    }

    #[test]
    fn a_ramp_is_laid_changed_and_its_twin_mirrored() {
        let blocks = cliff();
        let stamp = Stamp {
            width: 3,
            length: 3,
            cut: 1,
            edges: Edges::Natural,
        };
        let (r, fits) = locate(&blocks, [108.0, 60.0], stamp).unwrap();
        assert!(fits.is_ok(), "{fits:?}");
        let mut with = blocks.clone();
        with.ramps = laid(&blocks, r, Symmetry::None, 256);
        assert_eq!(with.ramps, vec![r]);
        // One block wider: half a block along the edge, its ends on the lattice.
        let wider = Stamp { width: 4, ..stamp };
        let after = changed(&with, 0, wider).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].width, 4);
        assert_eq!((after[0].z - r.z).abs(), 2);
        let longer = Stamp { length: 4, ..stamp };
        let after = changed(&with, 0, longer).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].length, 4);
        // Mirrored top to bottom, it falls the same way further down the cliff.
        let twin = mirrored(&r, Symmetry::MirrorZ, 256);
        assert_eq!((twin.x, twin.fall), (r.x, r.fall));
        assert_eq!(twin.z, 256 - r.z);
    }
}
