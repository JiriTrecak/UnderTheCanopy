//! The block editor's Ramp tool (D160): every ramp is one object of the map
//! (`canopy_content::map::ramp`). The tool holds a ramp's size, cut and edges; under the
//! pointer it locks onto the nearest spot on a cliff's edge where one fits, falling
//! straight out from it, and shows the ground it would make (red with the reason where
//! nothing fits). A click lays it, Shift-click takes the ramp under the pointer away.
//! Select picks a ramp by its ground; the panel changes it, each change one undo step
//! that makes its ground again.

use super::Symmetry;
use super::frame::{Frame, Pass};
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

/// The ramps after `index` takes `stamp`'s size, cut and edges, or why it cannot. Its
/// middle stays where it is (widths are even, so its ends stay on the cells' corners).
pub fn changed(blocks: &Blocks, index: usize, stamp: Stamp) -> Result<Vec<Ramp>, Refusal> {
    let old = *blocks
        .ramps
        .get(index)
        .ok_or_else(|| "No such ramp".to_string())?;
    let new = old.with(stamp);
    let others = ramp::occupied(blocks, Some(index));
    ramp::fit(blocks, &new, &others)?;
    let mut ramps = blocks.ramps.clone();
    ramps[index] = new;
    Ok(ramps)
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

/// A number stepped `step` at a time: `−`, the value, `+`, its name. The new
/// value when a button was pressed.
fn stepper(
    ui: &mut egui::Ui,
    value: u8,
    range: std::ops::RangeInclusive<u8>,
    step: u8,
    name: &str,
) -> Option<u8> {
    use crate::theme::*;
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        if ui
            .add_enabled(value >= *range.start() + step, egui::Button::new("−"))
            .on_hover_text(format!("{name} −{step}"))
            .clicked()
        {
            out = Some(value - step);
        }
        ui.label(
            egui::RichText::new(value.to_string())
                .monospace()
                .size(12.0)
                .color(TEXT),
        );
        if ui
            .add_enabled(value + step <= *range.end(), egui::Button::new("+"))
            .on_hover_text(format!("{name} +{step}"))
            .clicked()
        {
            out = Some(value + step);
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
    let over = session.blocks.category.over(session.blocks.mode);
    super::strip::heading(ui, over, "Ramp");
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
    if let Some(v) = stepper(ui, stamp.width, ramp::LEAST..=ramp::MOST, 2, "cells wide") {
        stamp.width = v;
    }
    if let Some(v) = stepper(ui, stamp.length, ramp::LEAST..=ramp::MOST, 1, "cells long") {
        stamp.length = v;
        stamp.cut = stamp.cut.min(v);
    }
    if let Some(v) = stepper(ui, stamp.cut, 0..=stamp.length, 1, "cells cut in") {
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
                session.blocks.selection.ramp_refused = None;
            }
            Err(why) => session.blocks.selection.ramp_refused = Some(why),
        }
    }
    if let Some(why) = &session.blocks.selection.ramp_refused {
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

/// Ramp's key again: straight or natural edges.
pub(super) fn switch_edges(state: &mut super::State) {
    use canopy_content::map::ramp::Edges;
    state.tools.ramp.edges = match state.tools.ramp.edges {
        Edges::Straight => Edges::Natural,
        Edges::Natural => Edges::Straight,
    };
}

/// A held ramp (Select's or Ramp's): its outline on its ground; Delete takes it away, the
/// cliff standing as before; Escape lets it go.
pub(super) fn held(session: &mut crate::map::Session, f: &Frame, pass: &mut Pass) {
    let Some(i) = session.blocks.selection.ramp else {
        return;
    };
    if i >= f.blocks.ramps.len() {
        session.blocks.selection.ramp = None;
        return;
    }
    if let Some(map) = session.map.as_ref() {
        let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
        outline(&f.painter, &|q| f.project(q), &ground, f.blocks, i);
    }
    if f.keys()
        && (f.input.key_pressed(egui::Key::Delete) || f.input.key_pressed(egui::Key::Backspace))
    {
        pass.edits.extend(super::remove_ramp(session, i));
        session.blocks.selection.ramp = None;
    } else if f.keys() && f.input.key_pressed(egui::Key::Escape) {
        session.blocks.selection.ramp = None;
    }
}

/// The Ramp tool's hooks: a stamp laid where it shows, `[` `]` its width.
pub(super) struct Hooks;

impl super::Tool for Hooks {
    fn grow(&self, state: &mut super::State, by: i32) -> bool {
        use canopy_content::map::ramp::{LEAST, MOST};
        state.tools.ramp.width =
            (state.tools.ramp.width as i32 + 2 * by).clamp(LEAST as i32, MOST as i32) as u8;
        true
    }

    /// Locks onto the nearest spot on a cliff's edge where its ramp fits and shows the
    /// ground it would make; red with the reason where none fits. Over a ramp, the ramp a
    /// click holds; Shift shows the ramp a click takes away.
    fn hover(
        &self,
        session: &mut crate::map::Session,
        f: &Frame,
        _pass: &mut Pass,
        _area: &super::Area,
        _c: (i32, i32),
        p: Vec3,
    ) {
        let Some(map) = session.map.as_ref() else {
            return;
        };
        let blocks = f.blocks;
        let to_screen = |q: Vec3| f.project(q);
        let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
        let state = &session.blocks;
        if f.shift {
            match blocks.ramp_under(p.x, p.z) {
                Some(i) => draw(
                    &f.painter,
                    &to_screen,
                    &ground,
                    blocks,
                    &blocks.ramps[i],
                    Mode::Refused,
                ),
                // An old ramp of blocks (D140).
                None => {
                    super::ramp::preview(
                        &f.painter,
                        &to_screen,
                        blocks,
                        super::ramp::Stamp::default(),
                        [p.x, p.z],
                        true,
                        f.symmetry,
                        f.map_size,
                    );
                }
            }
        } else if let Some(i) = blocks.ramp_under(p.x, p.z) {
            // Over a ramp: a click holds it.
            draw(
                &f.painter,
                &to_screen,
                &ground,
                blocks,
                &blocks.ramps[i],
                Mode::Selected,
            );
        } else if let Some((id, k)) = super::outlines::ramp_under(blocks, [p.x, p.z])
            && let Some(o) = blocks.outlines.iter().find(|o| o.id == id)
            && let Some(r) = blocks
                .curves
                .ramps
                .iter()
                .filter(|r| r.outline == id)
                .nth(k)
        {
            let on_ground =
                |q: [f32; 2]| to_screen(Vec3::new(q[0], ground(q[0], q[1]) + 0.15, q[1]));
            super::layout::band(
                &f.painter,
                &on_ground,
                &r.frame(o),
                Color32::from_rgba_unmultiplied(255, 214, 120, 40),
                Stroke::new(2.0, Color32::from_rgb(255, 214, 120)),
            );
        } else {
            let key = (
                ((p.x * 2.0).floor() as i32, (p.z * 2.0).floor() as i32),
                state.tools.ramp,
                session.loaded_at,
            );
            let found = match &state.caches.ramp_hover {
                Some(hover) if hover.key == key => hover.found.clone(),
                _ => locate(blocks, [p.x, p.z], state.tools.ramp),
            };
            let note = match &found {
                Some((r, fits)) => {
                    let mode = if fits.is_ok() {
                        Mode::Fits
                    } else {
                        Mode::Refused
                    };
                    draw(&f.painter, &to_screen, &ground, blocks, r, mode);
                    if fits.is_ok() && f.symmetry != Symmetry::None {
                        let twin = mirrored(r, f.symmetry, f.map_size);
                        draw(
                            &f.painter,
                            &to_screen,
                            &ground,
                            blocks,
                            &twin,
                            Mode::Selected,
                        );
                    }
                    fits.clone().err()
                }
                None => Some("No cliff edge near".into()),
            };
            if let (Some(why), Some(at)) = (&note, f.response.hover_pos()) {
                f.reason(at, why);
            }
            session.blocks.tools.ramp_note = note;
            session.blocks.caches.ramp_hover = Some(super::RampHover { key, found });
        }
    }

    /// A click lays the ramp where it shows, or holds the ramp under it; Shift takes the
    /// ramp under the pointer away (an old ramp of blocks, D140, when no ramp object is
    /// there).
    fn finish(
        &self,
        session: &mut crate::map::Session,
        f: &Frame,
        pass: &mut Pass,
        area: super::Area,
        _grabbed: bool,
    ) {
        let Some(&at) = area.path.first() else {
            return;
        };
        let blocks = f.blocks;
        if f.shift {
            match blocks.ramp_under(at[0], at[1]) {
                Some(i) => pass.edits.extend(super::remove_ramp(session, i)),
                None => {
                    let op = super::BlockOp {
                        area,
                        action: super::Action::Ramp {
                            point: Some(at),
                            stamp: super::ramp::Stamp::default(),
                            remove: true,
                        },
                    };
                    pass.edits.extend(super::apply(session, &op));
                }
            }
        } else if let Some(i) = blocks.ramp_under(at[0], at[1]) {
            session.blocks.selection.ramp = Some(i);
            session.blocks.selection.ramp_refused = None;
        } else if let Some((id, k)) = super::outlines::ramp_under(blocks, at) {
            super::outlines::hold_ramp(session, &id, k);
        } else if let Some((r, Ok(_))) = locate(blocks, at, session.blocks.tools.ramp) {
            session.blocks.selection.ramp = None;
            pass.edits.extend(super::place_ramp(session, r));
        }
    }

    fn overlay(&self, session: &mut crate::map::Session, f: &Frame, pass: &mut Pass) {
        held(session, f, pass);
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
            for x in 0..120 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        blocks
    }

    #[test]
    fn a_ramp_is_laid_changed_and_its_twin_mirrored() {
        let blocks = cliff();
        let stamp = Stamp {
            width: 12,
            length: 12,
            cut: 4,
            edges: Edges::Natural,
        };
        let (r, fits) = locate(&blocks, [108.0, 60.0], stamp).unwrap();
        assert!(fits.is_ok(), "{fits:?}");
        let mut with = blocks.clone();
        with.ramps = laid(&blocks, r, Symmetry::None, 256);
        assert_eq!(with.ramps, vec![r]);
        // Wider, about the same middle; an odd width is refused.
        let wider = Stamp { width: 16, ..stamp };
        let after = changed(&with, 0, wider).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!((after[0].width, after[0].z), (16, r.z));
        assert!(changed(&with, 0, Stamp { width: 13, ..stamp }).is_err());
        let longer = Stamp {
            length: 16,
            ..stamp
        };
        let after = changed(&with, 0, longer).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].length, 16);
        // Mirrored top to bottom, it falls the same way further down the cliff.
        let twin = mirrored(&r, Symmetry::MirrorZ, 256);
        assert_eq!((twin.x, twin.fall), (r.x, r.fall));
        assert_eq!(twin.z, 256 - r.z);
    }
}
