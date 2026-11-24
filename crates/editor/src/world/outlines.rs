//! The block editor's Outline tool (D191): cliffs and plateaus drawn as curves. Each
//! outline is one object of the map (`canopy_content::map::outline`, `terrain/outlines.json`)
//! at a level and of a kind, laid over the base layer into the cells whenever it changes.
//!
//! A click on open ground starts an outline (or Shift-click anywhere, or the panel's New
//! outline), clicks add points, a click on the first point or Enter closes it. A click
//! picks an outline by its area, its points by their handles, a stretch by its curve;
//! handles drag; Alt-click on the curve inserts a point; Delete removes the point (or the
//! outline held whole); Escape lets go. The panel sets the level (a button per level), the
//! kind, the order, a point's corner and a stretch's reroll and skirt. Every change is one undo step
//! that lays the outlines again; symmetry keeps the mirror's twin in step.
//!
//! A water outline is a lake (`terrain/curves.json`): the panel sets its free surface and
//! its depth in metres instead of a level. A held outline takes ramps on its edge: Add
//! ramp, then a click on the curve lays one there, falling out of the outline (or into
//! it); a click picks a ramp by its ground, a drag slides it along the curve, Delete takes
//! it away, and the panel sets its width, length, cut, edges and direction. The mirror's
//! twin gets the same lake and ramps.

use super::Symmetry;
use crate::map::Session;
use crate::tabs::Edit;
use crate::theme::*;
use canopy_content::map::blocks::{BASE_HEIGHT, Blocks, LEVEL_HEIGHT, MAX_LEVEL, WATER_BELOW};
use canopy_content::map::curves::{self, Direction, EdgeRamp, Lake, MAX_DEPTH};
use canopy_content::map::outline::{self, Outline, OutlineKind};
use canopy_content::map::ramp::{Edges, LEAST, MOST};
use egui::{Color32, Pos2, Shape, Stroke};
use glam::Vec3;

/// What a new ramp on an outline takes: metres across, along and cut in, its edges and
/// which way it falls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stamp {
    pub width: u8,
    pub length: u8,
    pub cut: u8,
    pub edges: Edges,
    pub direction: Direction,
}

impl Default for Stamp {
    fn default() -> Self {
        Self {
            width: 12,
            length: 16,
            cut: 0,
            edges: Edges::Straight,
            direction: Direction::Out,
        }
    }
}

/// The Outline tool's state.
#[derive(Debug, Clone)]
pub struct Tool {
    /// The outline held (by id), and its point or stretch.
    pub selected: Option<String>,
    pub point: Option<usize>,
    pub segment: Option<usize>,
    /// The points of an outline being drawn.
    pub drawing: Vec<[f32; 2]>,
    /// The next click starts an outline wherever it lands (the panel's New outline).
    pub armed: bool,
    /// A handle being dragged: (outline id, its point, where it is now).
    pub dragging: Option<(String, usize, [f32; 2])>,
    /// What a new outline takes.
    pub level: u8,
    pub kind: OutlineKind,
    /// What a new lake takes: its surface and depth, metres.
    pub surface: f32,
    pub depth: f32,
    /// The held outline's ramp: its index among the outline's ramps.
    pub ramp: Option<usize>,
    /// The next click on the held outline's curve lays a ramp there (Add ramp).
    pub ramping: bool,
    /// What a new ramp takes.
    pub stamp: Stamp,
    /// A ramp being slid along its curve: its index among the outline's ramps, and where
    /// it is now.
    pub ramp_drag: Option<(usize, f32)>,
    /// Why the last change was refused.
    pub refused: Option<String>,
    /// What a press where the pointer is takes: an outline (by id) and, when on one of
    /// its handles, that point (the hover shows it).
    pub hover: Option<(String, Option<usize>)>,
}

impl Default for Tool {
    fn default() -> Self {
        Self {
            selected: None,
            point: None,
            segment: None,
            drawing: Vec::new(),
            armed: false,
            dragging: None,
            level: 2,
            kind: OutlineKind::Ground,
            surface: level_water(1),
            depth: 2.0,
            ramp: None,
            ramping: false,
            stamp: Stamp::default(),
            ramp_drag: None,
            refused: None,
            hover: None,
        }
    }
}

impl Tool {
    pub fn select(&mut self, id: Option<String>) {
        if self.selected != id {
            self.ramping = false;
        }
        self.selected = id;
        self.point = None;
        self.segment = None;
        self.ramp = None;
        self.ramp_drag = None;
    }
}

/// The surface of level `level`'s water (D141, a quarter level under its ground), metres.
pub fn level_water(level: u8) -> f32 {
    BASE_HEIGHT + f32::from(level) * LEVEL_HEIGHT - WATER_BELOW
}

/// One change to an outline, as the panel, the view and MCP make it.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Point `i` to a place.
    Move(usize, [f32; 2]),
    /// A new point on stretch `i` (after point `i`).
    Insert(usize, [f32; 2]),
    /// Point `i` taken away.
    Remove(usize),
    /// Point `i` a corner, or smooth again.
    Sharp(usize, bool),
    /// Every point a corner or not at once.
    Corners(Vec<usize>),
    /// Every point anew.
    Points(Vec<[f32; 2]>),
    Level(u8),
    Kind(OutlineKind),
    /// Another seed for stretch `i` alone.
    Reroll(usize),
    /// Stretch `i`'s walls with their skirt (a rock kit's face rocks and rubble) or without.
    Skirt(usize, bool),
}

impl Change {
    fn label(&self) -> &'static str {
        match self {
            Change::Move(..) | Change::Points(_) => "Move an outline point",
            Change::Insert(..) => "Add an outline point",
            Change::Remove(_) => "Remove an outline point",
            Change::Sharp(..) | Change::Corners(_) => "Outline corner",
            Change::Level(_) => "Outline level",
            Change::Kind(_) => "Outline kind",
            Change::Reroll(_) => "Reroll outline rocks",
            Change::Skirt(..) => "Outline skirt",
        }
    }

    /// Does it to `o`, its points through `place` (the mirror's for a twin).
    fn apply(&self, o: &mut Outline, place: &dyn Fn([f32; 2]) -> [f32; 2]) {
        match self {
            Change::Move(i, p) => {
                if let Some(q) = o.points.get_mut(*i) {
                    *q = place(*p);
                }
            }
            Change::Insert(i, p) => o.insert(*i, place(*p)),
            Change::Remove(i) => o.remove(*i),
            Change::Sharp(i, on) => o.set_sharp(*i, *on),
            Change::Corners(list) => {
                o.sharp = Vec::new();
                for &i in list {
                    o.set_sharp(i, true);
                }
            }
            Change::Points(points) => o.points = points.iter().map(|p| place(*p)).collect(),
            Change::Level(level) => o.level = *level,
            Change::Kind(kind) => o.kind = *kind,
            Change::Reroll(i) => o.reroll(*i),
            Change::Skirt(i, on) => o.set_skirt(*i, *on),
        }
    }
}

/// A point to the centimetre, as outlines are stored.
pub fn snap(p: [f32; 2]) -> [f32; 2] {
    p.map(|v| (v * 100.0).round() / 100.0)
}

fn size(session: &Session) -> u32 {
    session.map.as_ref().map_or(0, |m| m.size)
}

/// The mirror of point `p` on the session's map.
fn mirror(session: &Session) -> impl Fn([f32; 2]) -> [f32; 2] + use<> {
    let (symmetry, size) = (session.blocks.symmetry, size(session));
    move |p| snap(symmetry.point(p, size))
}

/// The twin of outline `index` in the mirror: another whose points are its points
/// mirrored, in order.
fn twin(outlines: &[Outline], index: usize, place: &dyn Fn([f32; 2]) -> [f32; 2]) -> Option<usize> {
    let points: Vec<&[[f32; 2]]> = outlines.iter().map(|o| o.points.as_slice()).collect();
    super::curve::twin(&points, index, place)
}

/// The index of outline `id` and of its twin in the mirror (with symmetry on).
fn with_twin(
    session: &Session,
    outlines: &[Outline],
    id: &str,
) -> Result<(usize, Option<usize>), String> {
    let index = outlines
        .iter()
        .position(|o| o.id == id)
        .ok_or_else(|| format!("No outline {id}"))?;
    let place = mirror(session);
    let twin = (session.blocks.symmetry != Symmetry::None)
        .then(|| twin(outlines, index, &place))
        .flatten();
    Ok((index, twin))
}

/// An id no outline has.
fn fresh_id(outlines: &[Outline]) -> String {
    (1..)
        .map(|n| format!("outline-{n}"))
        .find(|id| outlines.iter().all(|o| &o.id != id))
        .unwrap_or_default()
}

/// The map's outlines set to `outlines` and laid again, one undo step; refused with the
/// first problem of the map check.
fn set(session: &mut Session, label: &str, outlines: Vec<Outline>) -> Result<Option<Edit>, String> {
    super::commit_curves(session, label, |blocks| {
        blocks.outlines = outlines;
        Ok(())
    })
}

fn outlines_of(session: &Session) -> Vec<Outline> {
    super::blocks_of(session).map_or_else(Vec::new, |b| b.outlines)
}

/// A new outline through `points` at `level` and of `kind` (its `sharp` points corners),
/// on top of the others, with its twin in the mirror: one undo step, and its id.
pub fn create(
    session: &mut Session,
    points: &[[f32; 2]],
    level: u8,
    kind: OutlineKind,
    sharp: &[usize],
) -> Result<(Option<Edit>, String), String> {
    create_with(session, points, level, kind, sharp, None)
}

/// [`create`]; a water outline with `lake` (surface, depth) is a lake, its twin too.
fn create_with(
    session: &mut Session,
    points: &[[f32; 2]],
    level: u8,
    kind: OutlineKind,
    sharp: &[usize],
    lake: Option<(f32, f32)>,
) -> Result<(Option<Edit>, String), String> {
    let lake = lake.filter(|_| kind == OutlineKind::Water);
    let mut outlines = outlines_of(session);
    let mut made = Outline {
        id: fresh_id(&outlines),
        points: points.iter().map(|p| snap(*p)).collect(),
        sharp: Vec::new(),
        level: lake.map_or(level, |(surface, _)| curves::level_for(surface)),
        kind,
        settings: Default::default(),
    };
    for &i in sharp {
        made.set_sharp(i, true);
    }
    let id = made.id.clone();
    let mut ids = vec![id.clone()];
    outlines.push(made.clone());
    if session.blocks.symmetry != Symmetry::None {
        let place = mirror(session);
        let mut twin = made.clone();
        twin.points = made.points.iter().map(|p| place(*p)).collect();
        twin.id = fresh_id(&outlines);
        if twin.points != made.points {
            ids.push(twin.id.clone());
            outlines.push(twin);
        }
    }
    let lakes: Vec<Lake> = lake.map_or_else(Vec::new, |(surface, depth)| {
        ids.iter()
            .map(|id| Lake {
                outline: id.clone(),
                surface,
                depth,
            })
            .collect()
    });
    let label = if lakes.is_empty() {
        "Draw an outline"
    } else {
        "Draw a lake"
    };
    let edit = super::commit_curves(session, label, |blocks| {
        blocks.outlines = outlines;
        blocks.curves.lakes.extend(lakes);
        Ok(())
    })?;
    Ok((edit, id))
}

/// Outline `id` changed, its twin in the mirror too: one undo step.
pub fn change(session: &mut Session, id: &str, change: Change) -> Result<Option<Edit>, String> {
    let mut outlines = outlines_of(session);
    let (index, twin) = with_twin(session, &outlines, id)?;
    let place = mirror(session);
    change.apply(&mut outlines[index], &|p| snap(p));
    if let Some(j) = twin {
        change.apply(&mut outlines[j], &place);
    }
    set(session, change.label(), outlines)
}

/// Outline `id` given several changes at once (MCP's `change`), its twin too: one undo
/// step.
pub fn change_all(
    session: &mut Session,
    id: &str,
    changes: Vec<Change>,
) -> Result<Option<Edit>, String> {
    let mut outlines = outlines_of(session);
    let (index, twin) = with_twin(session, &outlines, id)?;
    let place = mirror(session);
    for change in &changes {
        change.apply(&mut outlines[index], &snap);
        if let Some(j) = twin {
            change.apply(&mut outlines[j], &place);
        }
    }
    set(session, "Change an outline", outlines)
}

/// Outline `id` taken away (its twin in the mirror too): one undo step.
pub fn remove(session: &mut Session, id: &str) -> Result<Option<Edit>, String> {
    let mut outlines = outlines_of(session);
    let (_, twin) = with_twin(session, &outlines, id)?;
    let twin_id = twin.map(|j| outlines[j].id.clone());
    outlines.retain(|o| o.id != id && Some(&o.id) != twin_id.as_ref());
    if session.blocks.outline.selected.as_deref() == Some(id) {
        session.blocks.outline.select(None);
    }
    set(session, "Remove an outline", outlines)
}

/// Outline `id` moved to place `to` in the stack (0 the bottom): one undo step.
pub fn reorder(session: &mut Session, id: &str, to: usize) -> Result<Option<Edit>, String> {
    let mut outlines = outlines_of(session);
    let index = outlines
        .iter()
        .position(|o| o.id == id)
        .ok_or_else(|| format!("No outline {id}"))?;
    let o = outlines.remove(index);
    outlines.insert(to.min(outlines.len()), o);
    set(session, "Reorder outlines", outlines)
}

/// Outline `id` a lake with `surface` and `depth` (metres), its twin too: one undo step.
pub fn set_water(
    session: &mut Session,
    id: &str,
    surface: f32,
    depth: f32,
) -> Result<Option<Edit>, String> {
    let outlines = outlines_of(session);
    let (index, twin) = with_twin(session, &outlines, id)?;
    let round = |v: f32| (v * 100.0).round() / 100.0;
    let (surface, depth) = (round(surface), round(depth.clamp(0.0, MAX_DEPTH)));
    let ids: Vec<String> = std::iter::once(index)
        .chain(twin)
        .map(|i| outlines[i].id.clone())
        .collect();
    super::commit_curves(session, "Lake", |blocks| {
        for id in &ids {
            if let Some(o) = blocks.outlines.iter_mut().find(|o| &o.id == id) {
                o.kind = OutlineKind::Water;
                o.level = curves::level_for(surface);
            }
            let lake = Lake {
                outline: id.clone(),
                surface,
                depth,
            };
            match blocks.curves.lakes.iter_mut().find(|l| &l.outline == id) {
                Some(l) => *l = lake,
                None => blocks.curves.lakes.push(lake),
            }
        }
        Ok(())
    })
}

/// The indices among all ramps on outlines of outline `id`'s.
fn ramps_of(blocks: &Blocks, id: &str) -> Vec<usize> {
    (0..blocks.curves.ramps.len())
        .filter(|&k| blocks.curves.ramps[k].outline == id)
        .collect()
}

/// The ramp on an outline whose ground lies under world point `at` (the last laid first):
/// its outline's id and its index among that outline's ramps.
pub fn ramp_under(blocks: &Blocks, at: [f32; 2]) -> Option<(String, usize)> {
    blocks
        .curves
        .ramps
        .iter()
        .enumerate()
        .rev()
        .find_map(|(g, r)| {
            let o = blocks
                .outlines
                .iter()
                .find(|o| o.id == r.outline && o.points.len() >= 3)?;
            let f = r.frame(o);
            let (s, t) = f.st(at[0], at[1]);
            let inside = s >= -f.cut - 0.5 && s <= f.front() + 0.5 && t.abs() <= f.half + 0.5;
            let k = ramps_of(blocks, &o.id).iter().position(|&x| x == g)?;
            inside.then(|| (o.id.clone(), k))
        })
}

/// Holds ramp `k` of outline `id` in the Outlines tool (its panel, a drag along the curve,
/// Delete), which it takes up.
pub fn hold_ramp(session: &mut Session, id: &str, k: usize) {
    super::toolbar::enter_sub(&mut session.blocks, super::toolbar::Sub::Outlines);
    let state = &mut session.blocks.outline;
    state.drawing.clear();
    state.armed = false;
    state.select(Some(id.to_string()));
    state.ramp = Some(k);
    session.blocks.ramp_selected = None;
}

/// Whether ramp `r` stands on `blocks` beside the other ramps (all but ramp `skip` among
/// the ramps on outlines), and the levels it joins.
pub fn ramp_fits(blocks: &Blocks, r: &EdgeRamp, skip: Option<usize>) -> Result<(u8, u8), String> {
    let o = blocks
        .outlines
        .iter()
        .find(|o| o.id == r.outline)
        .ok_or_else(|| format!("No outline {}", r.outline))?;
    let ground = match skip {
        Some(k) => {
            let mut others = blocks.clone();
            if k < others.curves.ramps.len() {
                others.curves.ramps.remove(k);
            }
            others.ramp_ground()
        }
        None => blocks.ramp_ground(),
    };
    let cells = ground.map_or_else(Vec::new, |g| g.cells);
    curves::edge_fit(blocks, r, o, &cells)
}

/// The ramp `stamp` makes on outline `id` at `along`.
pub fn stamped(id: &str, along: f32, stamp: Stamp) -> EdgeRamp {
    EdgeRamp {
        outline: id.to_string(),
        along: (along * 1000.0).round() / 1000.0,
        width: stamp.width,
        length: stamp.length,
        cut: stamp.cut.min(stamp.length),
        edges: stamp.edges,
        direction: stamp.direction,
    }
}

/// A ramp laid on outline `id` at `along` as the tool's stamp makes it (and its twin on
/// the mirror's twin, where it fits): one undo step, or why it cannot stand.
pub fn add_ramp(session: &mut Session, id: &str, along: f32) -> Result<Option<Edit>, String> {
    let outlines = outlines_of(session);
    let (_, twin) = with_twin(session, &outlines, id)?;
    let twin_id = twin.map(|j| outlines[j].id.clone());
    let stamp = session.blocks.outline.stamp;
    super::commit_curves(session, "Lay a ramp on an outline", |blocks| {
        let r = stamped(id, along, stamp);
        ramp_fits(blocks, &r, None)?;
        blocks.curves.ramps.push(r.clone());
        if let Some(t) = twin_id {
            let mirrored = EdgeRamp { outline: t, ..r };
            if ramp_fits(blocks, &mirrored, None).is_ok() {
                blocks.curves.ramps.push(mirrored);
            }
        }
        Ok(())
    })
}

/// Ramp `k` of outline `id` (among the outline's ramps) and its twin's, both as indices
/// among all ramps on outlines: the twin outline's ramp at the same place, made alike.
fn ramp_and_twin(
    session: &Session,
    blocks: &Blocks,
    id: &str,
    k: usize,
) -> Result<(usize, Option<usize>), String> {
    let mine = ramps_of(blocks, id);
    let &g = mine
        .get(k)
        .ok_or_else(|| format!("No ramp {k} on outline {id}"))?;
    let (_, twin) = with_twin(session, &blocks.outlines, id)?;
    let r = &blocks.curves.ramps[g];
    let other = twin.and_then(|j| {
        let t = &blocks.outlines[j].id;
        blocks.curves.ramps.iter().position(|q| {
            &q.outline == t
                && EdgeRamp {
                    outline: r.outline.clone(),
                    ..q.clone()
                } == *r
        })
    });
    Ok((g, other))
}

/// Ramp `k` of outline `id` changed by `f`, its twin too where it still fits: one undo
/// step, or why it cannot stand so.
pub fn change_ramp(
    session: &mut Session,
    id: &str,
    k: usize,
    label: &str,
    f: impl Fn(&mut EdgeRamp),
) -> Result<Option<Edit>, String> {
    let blocks = super::blocks_of(session).ok_or("The map has no blocks")?;
    let (g, other) = ramp_and_twin(session, &blocks, id, k)?;
    super::commit_curves(session, label, |blocks| {
        let mut r = blocks.curves.ramps[g].clone();
        f(&mut r);
        r.cut = r.cut.min(r.length);
        ramp_fits(blocks, &r, Some(g))?;
        blocks.curves.ramps[g] = r;
        if let Some(h) = other {
            let mut t = blocks.curves.ramps[h].clone();
            f(&mut t);
            t.cut = t.cut.min(t.length);
            if ramp_fits(blocks, &t, Some(h)).is_ok() {
                blocks.curves.ramps[h] = t;
            }
        }
        Ok(())
    })
}

/// Ramp `k` of outline `id` taken away, its twin too: one undo step.
pub fn remove_ramp(session: &mut Session, id: &str, k: usize) -> Result<Option<Edit>, String> {
    let blocks = super::blocks_of(session).ok_or("The map has no blocks")?;
    let (g, other) = ramp_and_twin(session, &blocks, id, k)?;
    if session.blocks.outline.ramp == Some(k) {
        session.blocks.outline.ramp = None;
    }
    super::commit_curves(session, "Remove a ramp on an outline", |blocks| {
        let mut gone = vec![g];
        gone.extend(other);
        gone.sort_unstable();
        for k in gone.into_iter().rev() {
            blocks.curves.ramps.remove(k);
        }
        Ok(())
    })
}

/// "Level 2 · 6 m".
pub fn level_name(level: u8) -> String {
    let height = BASE_HEIGHT + f32::from(level) * LEVEL_HEIGHT;
    format!("Level {level} · {height} m")
}

/// The level picker: a dropdown of the levels named with their heights ("Level 2 · 6 m");
/// reached by Tab, the up and down arrows raise and lower the level. The level chosen
/// when it changed.
pub fn level_picker(ui: &mut egui::Ui, level: u8) -> Option<u8> {
    let names: Vec<(u8, String)> = (0..=MAX_LEVEL).map(|l| (l, level_name(l))).collect();
    let mut chosen = None;
    let width = ui.available_width();
    let response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            level_chip(ui, level);
            egui::ComboBox::from_id_salt("outline level")
                .selected_text(egui::RichText::new(level_name(level)).size(12.5))
                .width(width - 30.0)
                .height(420.0)
                .show_ui(ui, |ui| {
                    for (value, name) in &names {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            level_chip(ui, *value);
                            if ui.selectable_label(*value == level, name).clicked() {
                                chosen = Some(*value);
                            }
                        });
                    }
                })
                .response
        })
        .inner;
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Level");
        info.current_text_value = Some(level_name(level));
        info
    });
    // Reached by Tab, it takes the arrows (instead of moving the focus on).
    if response.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
        let step = ui.input_mut(|i| {
            i32::from(i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp))
                - i32::from(i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown))
        });
        if step != 0 {
            chosen = Some((i32::from(level) + step).clamp(0, i32::from(MAX_LEVEL)) as u8);
        }
    }
    chosen.filter(|c| *c != level)
}

/// A level's colour as Layout draws its ground, in a small square.
fn level_chip(ui: &mut egui::Ui, level: u8) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
    let [r, g, b] = super::layout::level_color(f32::from(level));
    ui.painter().rect(
        rect,
        4,
        Color32::from_rgb(r as u8, g as u8, b as u8),
        egui::Stroke::new(1.0, Color32::from_black_alpha(90)),
        egui::StrokeKind::Inside,
    );
}

/// The outline's kinds as tiles with their pictures (ground, rock, the void, a lake);
/// the one clicked when it changed.
fn kind_tiles(
    ui: &mut egui::Ui,
    palette: &mut super::palette::Palette,
    current: OutlineKind,
) -> Option<OutlineKind> {
    let kinds = OutlineKind::ALL;
    let width = super::gallery::tile_width(ui, kinds.len());
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for kind in kinds {
            let block = kind.block();
            let hint = match kind {
                OutlineKind::Ground => "Walkable ground at its level",
                OutlineKind::Closed => "Solid rock: nothing walks or builds",
                OutlineKind::Void => "A bottomless chasm",
                OutlineKind::Water => "A lake with its own surface and depth",
            };
            let clicked = super::gallery::tile(
                ui,
                width,
                kind.name(),
                Some(hint),
                None,
                kind == current,
                true,
                |ui, r| super::strip::picture(ui, palette, r, super::palette::Choice::Kind(block)),
            )
            .clicked();
            if clicked {
                chosen = Some(kind);
            }
        }
    });
    chosen.filter(|k| *k != current)
}

/// Records a change's outcome: its step, or why it was refused.
fn done(session: &mut Session, result: Result<Option<Edit>, String>, edits: &mut Vec<Edit>) {
    match result {
        Ok(edit) => {
            edits.extend(edit);
            session.blocks.outline.refused = None;
        }
        Err(why) => session.blocks.outline.refused = Some(why),
    }
}

/// The panel: the level and kind (of the outline held, or of the next one), a lake's
/// surface and depth, its order, its ramps, its point's corner and its stretch's reroll
/// and skirt.
pub fn panel(ui: &mut egui::Ui, session: &mut Session, edits: &mut Vec<Edit>) {
    use super::strip::{heading, note, section};
    heading(ui, "Layout", "Outlines");
    let blocks = super::blocks_of(session);
    let outlines = blocks
        .as_ref()
        .map_or_else(Vec::new, |b| b.outlines.clone());
    let tool = session.blocks.outline.clone();
    let held = tool
        .selected
        .as_ref()
        .and_then(|id| outlines.iter().find(|o| &o.id == id))
        .cloned();
    if held.is_none() && tool.selected.is_some() {
        session.blocks.outline.select(None);
    }
    if !tool.drawing.is_empty() {
        note(
            ui,
            "Click to add points; the first point or Enter closes. Escape cancels.",
        );
    } else if held.is_none() {
        ui.add_space(6.0);
        let new = ui.selectable_label(tool.armed, "New outline");
        if new.clicked() {
            session.blocks.outline.armed = !tool.armed;
        }
        note(
            ui,
            "Click open ground to start an outline, Shift-click anywhere. Click one to select it.",
        );
    }
    let (level, kind) = held
        .as_ref()
        .map_or((tool.level, tool.kind), |o| (o.level, o.kind));
    section(ui, "Kind");
    if let Some(chosen) = kind_tiles(ui, &mut session.blocks.palette, kind) {
        match &held {
            // Water makes the outline a lake at its level's water.
            Some(o) if chosen == OutlineKind::Water && o.kind != OutlineKind::Water => {
                let result = set_water(session, &o.id, level_water(o.level), tool.depth);
                done(session, result, edits);
            }
            Some(o) => {
                let result = change(session, &o.id, Change::Kind(chosen));
                done(session, result, edits);
            }
            // A new lake keeps the tool's surface (level 1's water at first).
            None => session.blocks.outline.kind = chosen,
        }
    }
    if kind == OutlineKind::Water {
        // A lake: its free surface and its depth.
        section(ui, "Lake");
        let lake = held
            .as_ref()
            .and_then(|o| blocks.as_ref().and_then(|b| b.curves.lake(&o.id).cloned()));
        let (surface, depth) = match (&held, &lake) {
            (_, Some(l)) => (l.surface, l.depth),
            (Some(o), None) => (level_water(o.level), tool.depth),
            (None, None) => (tool.surface, tool.depth),
        };
        let surface_now = super::curve::value(ui, "Surface", surface, -3.0..=45.0, 0.05, " m");
        let depth_now = super::curve::value(ui, "Depth", depth, 0.0..=MAX_DEPTH, 0.05, " m");
        if surface_now.is_some() || depth_now.is_some() {
            let (s, d) = (surface_now.unwrap_or(surface), depth_now.unwrap_or(depth));
            match &held {
                Some(o) => {
                    let result = set_water(session, &o.id, s, d);
                    done(session, result, edits);
                }
                None => {
                    let state = &mut session.blocks.outline;
                    state.surface = s;
                    state.depth = d.clamp(0.0, MAX_DEPTH);
                }
            }
        }
        note(
            ui,
            &format!(
                "{} at {}",
                if depth <= canopy_content::map::blocks::SHALLOW_DEPTH {
                    "Shallow"
                } else {
                    "Deep"
                },
                level_name(curves::level_for(surface))
            ),
        );
    } else {
        section(ui, "Level");
        if let Some(chosen) = level_picker(ui, level) {
            match &held {
                Some(o) => {
                    let result = change(session, &o.id, Change::Level(chosen));
                    done(session, result, edits);
                }
                None => session.blocks.outline.level = chosen,
            }
        }
    }
    if let Some(o) = &held {
        let index = outlines.iter().position(|x| x.id == o.id).unwrap_or(0);
        section(ui, "Order");
        ui.horizontal(|ui| {
            let top = index + 1 >= outlines.len();
            if ui
                .add_enabled(!top, egui::Button::new("Bring forward"))
                .clicked()
            {
                let result = reorder(session, &o.id, index + 1);
                done(session, result, edits);
            }
            if ui
                .add_enabled(index > 0, egui::Button::new("Send back"))
                .clicked()
            {
                let result = reorder(session, &o.id, index.saturating_sub(1));
                done(session, result, edits);
            }
        });
        if let Some(blocks) = &blocks
            && o.kind != OutlineKind::Water
        {
            ramps_panel(ui, session, blocks, o, edits);
        }
        if let Some(i) = tool.point.filter(|&i| i < o.points.len()) {
            section(ui, &format!("Point {}", i + 1));
            let mut sharp = o.is_sharp(i);
            if ui.checkbox(&mut sharp, "Sharp corner").changed() {
                let result = change(session, &o.id, Change::Sharp(i, sharp));
                done(session, result, edits);
            }
        }
        if let Some(i) = tool.segment.filter(|&i| i < o.points.len()) {
            section(ui, &format!("Stretch {}", i + 1));
            ui.horizontal(|ui| {
                if ui.button("Reroll").clicked() {
                    let result = change(session, &o.id, Change::Reroll(i));
                    done(session, result, edits);
                }
                ui.label(
                    egui::RichText::new(format!("Rocks {}", o.seed(i)))
                        .size(11.5)
                        .color(MUTED),
                );
            });
            let mut skirt = o.skirt(i);
            if ui
                .checkbox(&mut skirt, "Skirt")
                .on_hover_text("Rocks on this stretch's wall.")
                .changed()
            {
                let result = change(session, &o.id, Change::Skirt(i, skirt));
                done(session, result, edits);
            }
        }
        note(
            ui,
            "Drag points · Alt-click the curve adds one · Delete removes the point or the outline.",
        );
    }
    if let Some(why) = &session.blocks.outline.refused {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(why)
                .size(11.5)
                .color(Color32::from_rgb(240, 90, 80)),
        );
    }
}

/// The held outline's ramps: Add ramp and what a new one takes, or the ramp held, its
/// size, cut, edges and direction, and where it stands.
fn ramps_panel(
    ui: &mut egui::Ui,
    session: &mut Session,
    blocks: &Blocks,
    o: &Outline,
    edits: &mut Vec<Edit>,
) {
    use super::strip::{edges_choice, note, section, segments};
    let mine = ramps_of(blocks, &o.id);
    let tool = session.blocks.outline.clone();
    let held = tool.ramp.filter(|&k| k < mine.len());
    section(ui, "Ramps");
    ui.horizontal(|ui| {
        if ui.selectable_label(tool.ramping, "Add ramp").clicked() {
            let state = &mut session.blocks.outline;
            state.ramping = !tool.ramping;
            state.ramp = None;
        }
        let count = match mine.len() {
            0 => "No ramps".to_string(),
            1 => "1 ramp".to_string(),
            n => format!("{n} ramps"),
        };
        ui.label(egui::RichText::new(count).size(11.5).color(MUTED));
    });
    let directions = [(Direction::Out, "Out"), (Direction::In, "In")];
    match held {
        None => {
            if tool.ramping {
                note(ui, "Click the curve where the ramp goes.");
            }
            let stamp = &mut session.blocks.outline.stamp;
            let (least, most) = (LEAST, MOST);
            ui.add(
                egui::Slider::new(&mut stamp.width, least..=most)
                    .text("Width")
                    .suffix(" m"),
            );
            ui.add(
                egui::Slider::new(&mut stamp.length, least..=most)
                    .text("Length")
                    .suffix(" m"),
            );
            let length = stamp.length;
            ui.add(
                egui::Slider::new(&mut stamp.cut, 0..=length)
                    .text("Cut in")
                    .suffix(" m"),
            );
            stamp.cut = stamp.cut.min(stamp.length);
            if let Some(d) = segments(ui, stamp.direction, &directions) {
                stamp.direction = d;
            }
            if let Some(e) = edges_choice(ui, stamp.edges) {
                stamp.edges = e;
            }
        }
        Some(k) => {
            let r = blocks.curves.ramps[mine[k]].clone();
            section(ui, &format!("Ramp {}", k + 1));
            let id = o.id.clone();
            let size = |v: f32| v.round().clamp(f32::from(LEAST), f32::from(MOST)) as u8;
            let range = f32::from(LEAST)..=f32::from(MOST);
            if let Some(v) =
                super::curve::value(ui, "Width", f32::from(r.width), range.clone(), 1.0, " m")
            {
                let result = change_ramp(session, &id, k, "Ramp width", |r| r.width = size(v));
                done(session, result, edits);
            }
            if let Some(v) =
                super::curve::value(ui, "Length", f32::from(r.length), range, 1.0, " m")
            {
                let result = change_ramp(session, &id, k, "Ramp length", |r| r.length = size(v));
                done(session, result, edits);
            }
            if let Some(v) = super::curve::value(
                ui,
                "Cut in",
                f32::from(r.cut),
                0.0..=f32::from(r.length),
                1.0,
                " m",
            ) {
                let cut = v.round().clamp(0.0, f32::from(r.length)) as u8;
                let result = change_ramp(session, &id, k, "Ramp cut", |r| r.cut = cut);
                done(session, result, edits);
            }
            if let Some(d) = segments(ui, r.direction, &directions) {
                let result = change_ramp(session, &id, k, "Ramp direction", |r| r.direction = d);
                done(session, result, edits);
            }
            if let Some(e) = edges_choice(ui, r.edges) {
                let result = change_ramp(session, &id, k, "Ramp edges", |r| r.edges = e);
                done(session, result, edits);
            }
            match ramp_fits(blocks, &r, Some(mine[k])) {
                Ok((top, bottom)) => note(ui, &format!("Falls from level {top} to {bottom}")),
                Err(why) => note(ui, &why),
            }
            if ui.button("Remove ramp").clicked() {
                let result = remove_ramp(session, &id, k);
                done(session, result, edits);
            }
            note(ui, "Drag it along the curve · Delete removes it.");
        }
    }
}

/// What the view gives the tool each frame.
pub struct View<'a> {
    pub painter: &'a egui::Painter,
    pub to_screen: &'a dyn Fn(Vec3) -> Option<Pos2>,
    pub ground: &'a dyn Fn(f32, f32) -> f32,
    pub response: &'a egui::Response,
    pub input: &'a egui::InputState,
    /// The ground under the pointer (world x, z).
    pub at: Option<[f32; 2]>,
    /// Whether keys go to the view (the pointer over it, no field typing).
    pub keys: bool,
    /// A press that only closes an open picker.
    pub dismissing: bool,
}

const GOLD: Color32 = Color32::from_rgb(255, 214, 120);
const RED: Color32 = Color32::from_rgb(240, 90, 80);
/// How near on screen a handle or the curve takes a click, pixels.
const HANDLE: f32 = 12.0;
const CURVE: f32 = 9.0;
/// How near on screen to the curve Add ramp shows and lays a ramp, pixels.
const RAMP_REACH: f32 = 28.0;

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The Outline tool in the view: draws the outlines, takes clicks, drags and keys.
pub fn show(session: &mut Session, view: &View) -> Vec<Edit> {
    let mut edits = Vec::new();
    let Some(blocks) = super::blocks_seen(session) else {
        return edits;
    };
    let outlines = blocks.outlines.clone();
    let on_screen =
        |p: [f32; 2]| (view.to_screen)(Vec3::new(p[0], (view.ground)(p[0], p[1]) + 0.15, p[1]));
    // A point of an outline on the screen, at the outline's own level (a void's on the
    // ground), so its curve runs level over the cliffs it makes.
    let on_level = |o: &Outline, p: [f32; 2]| {
        let y = match o.kind {
            OutlineKind::Void => (view.ground)(p[0], p[1]),
            _ => BASE_HEIGHT + f32::from(o.level) * LEVEL_HEIGHT,
        };
        (view.to_screen)(Vec3::new(p[0], y + 0.15, p[1]))
    };
    // A curve on the screen: its points with the stretch each lies on.
    let screen_curve = |o: &Outline| -> Vec<(Pos2, usize)> {
        o.curve()
            .iter()
            .filter_map(|s| on_level(o, [s.p[0] as f32, s.p[1] as f32]).map(|q| (q, s.segment)))
            .collect()
    };
    let pointer = view
        .response
        .hover_pos()
        .or(view.response.interact_pointer_pos());
    let tool = session.blocks.outline.clone();
    let held = tool
        .selected
        .as_ref()
        .and_then(|id| outlines.iter().position(|o| &o.id == id));
    // The held outline's handle under a screen point.
    let handle_at = |q: Pos2| -> Option<usize> {
        let o = &outlines[held?];
        o.points
            .iter()
            .enumerate()
            .filter_map(|(i, p)| on_level(o, *p).map(|s| (i, s.distance(q))))
            .filter(|(_, d)| *d < HANDLE)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    // The held outline's stretch under a screen point.
    let stretch_at = |q: Pos2| -> Option<usize> {
        let curve = screen_curve(&outlines[held?]);
        let n = curve.len();
        (0..n)
            .map(|k| {
                let (a, b) = (curve[k], curve[(k + 1) % n]);
                (a.1, distance_to_segment(q, a.0, b.0))
            })
            .filter(|(_, d)| *d < CURVE)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    // A handle under a screen point: the held outline's first, else the nearest of any
    // other's (a press there takes that outline and its point): (outline, point).
    let any_handle_at = |q: Pos2| -> Option<(usize, usize)> {
        if let (Some(h), Some(i)) = (held, handle_at(q)) {
            return Some((h, i));
        }
        outlines
            .iter()
            .enumerate()
            .flat_map(|(k, o)| {
                o.points
                    .iter()
                    .enumerate()
                    .filter_map(move |(i, p)| on_level(o, *p).map(|s| (k, i, s.distance(q))))
            })
            .filter(|(_, _, d)| *d < HANDLE)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(k, i, _)| (k, i))
    };
    // The outline whose curve runs nearest a screen point, within reach: a thin line is
    // taken before the wide area round it.
    let line_at = |q: Pos2| -> Option<usize> {
        outlines
            .iter()
            .enumerate()
            .filter_map(|(k, o)| {
                let curve = screen_curve(o);
                let n = curve.len();
                (0..n)
                    .map(|j| distance_to_segment(q, curve[j].0, curve[(j + 1) % n].0))
                    .filter(|d| *d < CURVE)
                    .min_by(f32::total_cmp)
                    .map(|d| (k, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    };
    // The held outline's ramps, as indices among all ramps on outlines.
    let mine = held.map_or_else(Vec::new, |h| ramps_of(&blocks, &outlines[h].id));
    // The held outline's ramp whose ground lies under world point `at` (its index among
    // the outline's ramps).
    let ramp_at = |at: [f32; 2]| -> Option<usize> {
        let o = &outlines[held?];
        mine.iter().enumerate().rev().find_map(|(k, &g)| {
            let f = blocks.curves.ramps[g].frame(o);
            let (s, t) = f.st(at[0], at[1]);
            (s >= -f.cut - 0.5 && s <= f.front() + 0.5 && t.abs() <= f.half + 0.5).then_some(k)
        })
    };
    // Where along the held outline's curve the pointer lies, when near it on screen.
    let along_at = |at: [f32; 2], q: Pos2| -> Option<f32> {
        let o = &outlines[held?];
        let (along, _) = outline::nearest(&o.curve(), [f64::from(at[0]), f64::from(at[1])])?;
        let (p, _) = o.at(along);
        let s = on_level(o, [p[0] as f32, p[1] as f32])?;
        (s.distance(q) < RAMP_REACH).then_some(along as f32)
    };

    // Dragging a handle, or a ramp along its curve.
    if view.response.drag_started_by(egui::PointerButton::Primary)
        && tool.drawing.is_empty()
        && !view.dismissing
        && let Some(origin) = view.input.pointer.press_origin()
    {
        if let Some((h, i)) = any_handle_at(origin) {
            let id = outlines[h].id.clone();
            let state = &mut session.blocks.outline;
            if held != Some(h) {
                state.select(Some(id.clone()));
            }
            state.dragging = Some((id, i, outlines[h].points[i]));
            state.point = Some(i);
            state.segment = None;
            state.ramp = None;
        } else if let Some(at) = view.at
            && held.is_some()
            && let Some(k) = ramp_at(at)
        {
            let state = &mut session.blocks.outline;
            state.ramp_drag = Some((k, blocks.curves.ramps[mine[k]].along));
            state.ramp = Some(k);
            state.point = None;
            state.segment = None;
        }
    }
    if let Some((id, i, _)) = session.blocks.outline.dragging.clone() {
        if let Some(at) = view.at {
            session.blocks.outline.dragging = Some((id.clone(), i, snap(at)));
        }
        if view.response.drag_stopped_by(egui::PointerButton::Primary)
            || !view.input.pointer.primary_down()
        {
            let to = session.blocks.outline.dragging.take().map(|d| d.2);
            if let Some(to) = to {
                let result = change(session, &id, Change::Move(i, to));
                done(session, result, &mut edits);
            }
        }
    } else if let Some((k, _)) = session.blocks.outline.ramp_drag {
        if let (Some(at), Some(h)) = (view.at, held)
            && let Some((along, _)) =
                outline::nearest(&outlines[h].curve(), [f64::from(at[0]), f64::from(at[1])])
        {
            session.blocks.outline.ramp_drag = Some((k, along as f32));
        }
        if view.response.drag_stopped_by(egui::PointerButton::Primary)
            || !view.input.pointer.primary_down()
        {
            let to = session.blocks.outline.ramp_drag.take().map(|d| d.1);
            if let (Some(to), Some(h)) = (to, held) {
                let id = outlines[h].id.clone();
                let along = (to * 1000.0).round() / 1000.0;
                let result = change_ramp(session, &id, k, "Move a ramp on an outline", |r| {
                    r.along = along
                });
                done(session, result, &mut edits);
            }
        }
    } else if view.response.clicked_by(egui::PointerButton::Primary)
        && !view.dismissing
        && let (Some(at), Some(q)) = (view.at, pointer)
    {
        if let (true, Some(h), Some(along)) = (tool.ramping, held, along_at(at, q)) {
            // Add ramp: a click on the curve lays one there.
            let id = outlines[h].id.clone();
            let before = mine.len();
            let result = add_ramp(session, &id, along);
            let ok = matches!(result, Ok(Some(_)));
            done(session, result, &mut edits);
            if ok {
                let state = &mut session.blocks.outline;
                state.ramping = false;
                state.ramp = Some(before);
            }
        } else if let Some(k) = held.and_then(|_| ramp_at(at))
            && !view.input.modifiers.alt
            && handle_at(q).is_none()
        {
            let state = &mut session.blocks.outline;
            state.ramp = Some(k);
            state.point = None;
            state.segment = None;
        } else {
            click(
                session,
                &outlines,
                at,
                q,
                view.input.modifiers,
                &handle_at,
                &stretch_at,
                &any_handle_at,
                &line_at,
                &mut edits,
            );
        }
    }
    // What a press where the pointer is would take, shown before it is pressed.
    let state = &session.blocks.outline;
    let hover = match (pointer, view.at) {
        (Some(q), Some(_)) if state.dragging.is_none() && state.drawing.is_empty() => {
            any_handle_at(q)
                .map(|(k, i)| (k, Some(i)))
                .or_else(|| held.filter(|_| stretch_at(q).is_some()).map(|h| (h, None)))
                .or_else(|| line_at(q).map(|k| (k, None)))
        }
        _ => None,
    };
    session.blocks.outline.hover = hover.map(|(k, i)| (outlines[k].id.clone(), i));

    // Keys.
    if view.keys {
        let state = &mut session.blocks.outline;
        if view.input.key_pressed(egui::Key::Enter) && state.drawing.len() >= 3 {
            let points = std::mem::take(&mut state.drawing);
            finish(session, &points, &mut edits);
        } else if view.input.key_pressed(egui::Key::Escape) {
            if !state.drawing.is_empty() || state.armed {
                state.drawing.clear();
                state.armed = false;
            } else if state.ramping {
                state.ramping = false;
            } else if state.ramp.is_some() {
                state.ramp = None;
            } else {
                state.select(None);
            }
        } else if (view.input.key_pressed(egui::Key::Delete)
            || view.input.key_pressed(egui::Key::Backspace))
            && let Some(id) = state.selected.clone()
        {
            let result = match (state.ramp, state.point) {
                (Some(k), _) => {
                    state.ramp = None;
                    remove_ramp(session, &id, k)
                }
                (None, Some(i)) => {
                    state.point = None;
                    change(session, &id, Change::Remove(i))
                }
                (None, None) => remove(session, &id),
            };
            done(session, result, &mut edits);
        }
    }

    // Drawn: every outline, the held one in gold with its handles, a stretch held in
    // blue; the one being drawn up to the pointer.
    let tool = session.blocks.outline.clone();
    for o in &outlines {
        let mut o = o.clone();
        let selected = tool.selected.as_ref() == Some(&o.id);
        if let Some((id, i, p)) = &tool.dragging
            && id == &o.id
            && let Some(q) = o.points.get_mut(*i)
        {
            *q = *p;
        }
        let curve = screen_curve(&o);
        if curve.len() < 2 {
            continue;
        }
        let mut points: Vec<Pos2> = curve.iter().map(|c| c.0).collect();
        points.push(points[0]);
        // The outline under the pointer brighter, with its points: what a click takes.
        let hovered = tool.hover.as_ref().filter(|(id, _)| *id == o.id);
        let (width, color) = if selected {
            (2.5, GOLD)
        } else if hovered.is_some() {
            (2.5, Color32::from_white_alpha(235))
        } else {
            (1.5, Color32::from_white_alpha(170))
        };
        view.painter
            .add(Shape::line(points, Stroke::new(width, color)));
        if let Some((_, Some(i))) = hovered
            && let Some(q) = o.points.get(*i).and_then(|p| on_level(&o, *p))
        {
            view.painter.circle_stroke(q, 8.0, Stroke::new(1.5, color));
        }
        if !selected {
            if hovered.is_some() {
                for p in &o.points {
                    if let Some(q) = on_level(&o, *p) {
                        view.painter.circle(q, 3.5, PANEL, Stroke::new(1.5, color));
                    }
                }
            }
            continue;
        }
        if let Some(s) = tool.segment {
            let stretch: Vec<Pos2> = curve
                .iter()
                .filter(|c| c.1 == s)
                .map(|c| c.0)
                .chain(
                    o.points
                        .get((s + 1) % o.points.len())
                        .and_then(|p| on_level(&o, *p)),
                )
                .collect();
            if stretch.len() > 1 {
                view.painter
                    .add(Shape::line(stretch, Stroke::new(4.0, ACCENT)));
            }
        }
        // Its ramps: the one held in gold (where a drag slides it).
        let to_screen = |p: [f32; 2]| on_screen(p);
        for (k, &g) in ramps_of(&blocks, &o.id).iter().enumerate() {
            if tool.ramp != Some(k) {
                continue;
            }
            let mut r = blocks.curves.ramps[g].clone();
            if let Some((dk, along)) = tool.ramp_drag
                && dk == k
            {
                r.along = along;
            }
            super::layout::band(
                view.painter,
                &to_screen,
                &r.frame(&o),
                GOLD.gamma_multiply(0.25),
                Stroke::new(2.0, GOLD),
            );
        }
        for (i, p) in o.points.iter().enumerate() {
            let Some(q) = on_level(&o, *p) else {
                continue;
            };
            let fill = if tool.point == Some(i) { GOLD } else { PANEL };
            let stroke = Stroke::new(1.5, GOLD);
            if o.is_sharp(i) {
                let r = egui::Rect::from_center_size(q, egui::vec2(9.0, 9.0));
                view.painter
                    .rect(r, 1, fill, stroke, egui::StrokeKind::Middle);
            } else {
                view.painter.circle(q, 4.5, fill, stroke);
            }
        }
    }
    // Add ramp: the ramp a click would lay, gold where it fits, red with the reason.
    if tool.ramping
        && let (Some(h), Some(at), Some(q)) = (held, view.at, pointer)
        && let Some(along) = along_at(at, q)
    {
        let o = &outlines[h];
        let r = stamped(&o.id, along, tool.stamp);
        let fits = ramp_fits(&blocks, &r, None);
        let color = if fits.is_ok() { GOLD } else { RED };
        let to_screen = |p: [f32; 2]| on_screen(p);
        super::layout::band(
            view.painter,
            &to_screen,
            &r.frame(o),
            color.gamma_multiply(0.25),
            Stroke::new(2.0, color),
        );
        if let Err(why) = fits {
            view.painter.text(
                q + egui::vec2(14.0, 14.0),
                egui::Align2::LEFT_TOP,
                why,
                egui::FontId::proportional(12.0),
                RED,
            );
        }
    }
    if !tool.drawing.is_empty() {
        let mut points: Vec<Pos2> = tool.drawing.iter().filter_map(|p| on_screen(*p)).collect();
        if let Some(at) = view.at.and_then(on_screen) {
            points.push(at);
        }
        if points.len() > 1 {
            view.painter
                .add(Shape::line(points.clone(), Stroke::new(2.0, GOLD)));
        }
        for (k, q) in points.iter().take(tool.drawing.len()).enumerate() {
            let r = if k == 0 { 6.0 } else { 4.0 };
            view.painter.circle(*q, r, PANEL, Stroke::new(1.5, GOLD));
        }
    }
    edits
}

/// A click of the tool at world point `at` (screen `q`).
#[allow(clippy::too_many_arguments)]
fn click(
    session: &mut Session,
    outlines: &[Outline],
    at: [f32; 2],
    q: Pos2,
    modifiers: egui::Modifiers,
    handle_at: &dyn Fn(Pos2) -> Option<usize>,
    stretch_at: &dyn Fn(Pos2) -> Option<usize>,
    any_handle_at: &dyn Fn(Pos2) -> Option<(usize, usize)>,
    line_at: &dyn Fn(Pos2) -> Option<usize>,
    edits: &mut Vec<Edit>,
) {
    let size = size(session) as f32;
    let halo = canopy_content::map::MAP_HALO as f32;
    let at = snap(at.map(|v| v.clamp(-halo, size + halo)));
    // Drawing: the first point closes, any other click adds one.
    let drawing = &session.blocks.outline.drawing;
    if let Some(&first) = drawing.first() {
        let near = ((first[0] - at[0]).powi(2) + (first[1] - at[1]).powi(2)).sqrt() < 0.75;
        let closes = drawing.len() >= 3 && (near || handle_near_first(session, q));
        let state = &mut session.blocks.outline;
        if closes {
            let points = std::mem::take(&mut state.drawing);
            finish(session, &points, edits);
        } else {
            state.drawing.push(at);
        }
        return;
    }
    let state = &mut session.blocks.outline;
    if state.armed || modifiers.shift {
        state.armed = false;
        state.select(None);
        state.drawing = vec![at];
        return;
    }
    let held = state
        .selected
        .as_ref()
        .and_then(|id| outlines.iter().find(|o| &o.id == id))
        .cloned();
    if let Some(o) = &held {
        if modifiers.alt
            && let Some(i) = stretch_at(q)
        {
            let result = change(session, &o.id, Change::Insert(i, at));
            let ok = result.is_ok();
            done(session, result, edits);
            if ok {
                session.blocks.outline.point = Some(i + 1);
                session.blocks.outline.segment = None;
            }
            return;
        }
        if let Some(i) = handle_at(q) {
            state.point = Some(i);
            state.segment = None;
            state.ramp = None;
            return;
        }
        if let Some(i) = stretch_at(q) {
            state.segment = Some(i);
            state.point = None;
            state.ramp = None;
            return;
        }
    }
    // Another outline's point: that outline, held at that point.
    if let Some((k, i)) = any_handle_at(q) {
        state.select(Some(outlines[k].id.clone()));
        state.point = Some(i);
        return;
    }
    // An outline by its curve, else by its area, the topmost first.
    let under = line_at(q).map(|k| &outlines[k]).or_else(|| {
        outlines
            .iter()
            .rev()
            .find(|o| o.contains(f64::from(at[0]), f64::from(at[1])))
    });
    match (under, held) {
        (Some(o), _) => state.select(Some(o.id.clone())),
        (None, Some(_)) => state.select(None),
        (None, None) => state.drawing = vec![at],
    }
}

/// Whether screen point `q` is on the first point of the outline being drawn.
fn handle_near_first(session: &Session, q: Pos2) -> bool {
    let (Some(first), Some((projection, rect))) = (
        session.blocks.outline.drawing.first(),
        session.blocks.last_view,
    ) else {
        return false;
    };
    let y = session
        .map
        .as_ref()
        .map_or(0.0, |m| crate::map::tools::ground_at(m, first[0], first[1]));
    crate::map::view::project(projection, rect, Vec3::new(first[0], y + 0.15, first[1]))
        .is_some_and(|p| p.distance(q) < HANDLE + 3.0)
}

/// The outline drawn through `points` made, held (a water outline a lake with the tool's
/// surface and depth): one undo step.
fn finish(session: &mut Session, points: &[[f32; 2]], edits: &mut Vec<Edit>) {
    let state = &session.blocks.outline;
    let (level, kind) = (state.level, state.kind);
    let lake = (kind == OutlineKind::Water).then_some((state.surface, state.depth));
    match create_with(session, points, level, kind, &[], lake) {
        Ok((edit, id)) => {
            edits.extend(edit);
            session.blocks.outline.select(Some(id));
            session.blocks.outline.refused = None;
        }
        Err(why) => session.blocks.outline.refused = Some(why),
    }
}

/// Runs a curve tool's `show` with the view it draws in and takes the pointer from.
pub(super) fn in_view(
    session: &mut Session,
    f: &super::frame::Frame,
    show: impl FnOnce(&mut Session, &View) -> Vec<Edit>,
) -> Vec<Edit> {
    let Some(map) = session.map.clone() else {
        return Vec::new();
    };
    let to_screen = |q: Vec3| f.project(q);
    let ground = |x: f32, z: f32| crate::map::tools::ground_at(&map, x, z);
    let view = View {
        painter: &f.painter,
        to_screen: &to_screen,
        ground: &ground,
        response: f.response,
        input: f.input,
        at: f.column.map(|(_, p)| [p.x, p.z]),
        keys: f.keys(),
        dismissing: session.blocks.dismissing,
    };
    show(session, &view)
}

/// The Outline tool takes its own clicks and drags.
pub(super) struct Hooks;

impl super::Tool for Hooks {
    fn clicks(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        pass: &mut super::frame::Pass,
    ) {
        pass.edits.extend(in_view(session, f, show));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(id: &str) -> Outline {
        Outline {
            id: id.into(),
            points: vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]],
            sharp: Vec::new(),
            level: 2,
            kind: OutlineKind::Ground,
            settings: Default::default(),
        }
    }

    /// A twin is found by its mirrored points, and a change done to both keeps them twins.
    #[test]
    fn a_change_keeps_the_mirror_twin_in_step() {
        let place = |p: [f32; 2]| snap(Symmetry::MirrorX.point(p, 128));
        let a = square("a");
        let mut b = square("b");
        b.points = a.points.iter().map(|p| place(*p)).collect();
        let mut c = square("c");
        c.points[0] = [12.0, 10.0];
        let mut outlines = vec![a, b, c];
        assert_eq!(twin(&outlines, 0, &place), Some(1));
        assert_eq!(twin(&outlines, 2, &place), None);
        for change in [
            Change::Move(1, [33.25, 8.5]),
            Change::Insert(2, [31.0, 20.0]),
            Change::Sharp(0, true),
            Change::Level(4),
        ] {
            change.apply(&mut outlines[0], &snap);
            change.apply(&mut outlines[1], &place);
            assert_eq!(twin(&outlines, 0, &place), Some(1), "{change:?}");
        }
        assert_eq!(outlines[1].sharp, vec![0]);
        assert_eq!(outlines[1].level, 4);
        assert_eq!(fresh_id(&outlines), "outline-1");
    }

    /// A lake's level is the one whose water lies nearest its surface, as the tool's
    /// default surface for a level is that level's water.
    #[test]
    fn a_level_water_surface_keeps_its_level() {
        for level in 0..=MAX_LEVEL {
            assert_eq!(curves::level_for(level_water(level)), level);
        }
    }
}
