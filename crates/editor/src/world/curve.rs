//! What the River and Hill tools share (D191): a curve of control points drawn, picked,
//! dragged and edited in the view, as the Outline tool's are. A river is an open curve,
//! a hill a closed one; both live in `terrain/curves.json`
//! (`canopy_content::map::curves`).
//!
//! A click on open ground starts one (or Shift-click anywhere, or the panel's New), clicks
//! add points; a hill closes on its first point, a river ends on its last point; Enter
//! finishes either, Escape cancels. A click picks one (a hill by its area, a river by its
//! curve), its points by their handles; handles drag; Alt-click on the curve inserts a
//! point; Delete removes the point held (or the whole curve). Every change is one undo
//! step that lays the map's curves again; symmetry makes the twin in the mirror on create
//! and keeps it in step (found by its mirrored points).

use super::Symmetry;
use super::outlines::{View, snap};
use crate::map::Session;
use crate::tabs::Edit;
use crate::theme::*;
use canopy_content::map::curves::{Curves, Hill, River};
use canopy_content::map::outline::{self, Sample};
use egui::{Color32, Pos2, Shape, Stroke};
use glam::Vec3;

/// A curve tool's state.
#[derive(Debug, Clone, Default)]
pub struct Tool {
    /// The curve held (by id), and its point.
    pub selected: Option<String>,
    pub point: Option<usize>,
    /// The points of a curve being drawn.
    pub drawing: Vec<[f32; 2]>,
    /// The next click starts a curve wherever it lands (the panel's New).
    pub armed: bool,
    /// A handle being dragged: (curve id, its point, where it is now).
    pub dragging: Option<(String, usize, [f32; 2])>,
    /// Why the last change was refused.
    pub refused: Option<String>,
    /// What a press where the pointer is takes: a curve (by id) and, when on one of its
    /// handles, that point (the hover shows it).
    pub hover: Option<(String, Option<usize>)>,
}

impl Tool {
    pub fn select(&mut self, id: Option<String>) {
        self.selected = id;
        self.point = None;
    }
}

/// A river or a hill, as the tools edit it.
pub trait Course: Clone + PartialEq + Sized {
    /// A closed loop (a hill) or an open curve (a river).
    const CLOSED: bool;
    /// "river", "hill": ids and labels.
    const NOUN: &'static str;
    fn all(curves: &Curves) -> &Vec<Self>;
    fn all_mut(curves: &mut Curves) -> &mut Vec<Self>;
    fn tool(state: &super::State) -> &Tool;
    fn tool_mut(state: &mut super::State) -> &mut Tool;
    /// A new one through `points`, with what the tool gives a new one.
    fn made(id: String, points: Vec<[f32; 2]>, state: &super::State) -> Self;
    fn id(&self) -> &str;
    fn set_id(&mut self, id: String);
    fn points(&self) -> &[[f32; 2]];
    fn points_mut(&mut self) -> &mut Vec<[f32; 2]>;
    fn sharp(&self) -> &[usize];
    fn sharp_mut(&mut self) -> &mut Vec<usize>;
    /// A point's values inserted at `at` (between its neighbours'), kept with the points.
    fn insert_values(&mut self, _at: usize) {}
    /// Point `i`'s values taken away with it.
    fn remove_values(&mut self, _i: usize) {}
}

impl Course for River {
    const CLOSED: bool = false;
    const NOUN: &'static str = "river";
    fn all(curves: &Curves) -> &Vec<Self> {
        &curves.rivers
    }
    fn all_mut(curves: &mut Curves) -> &mut Vec<Self> {
        &mut curves.rivers
    }
    fn tool(state: &super::State) -> &Tool {
        &state.tools.river.curve
    }
    fn tool_mut(state: &mut super::State) -> &mut Tool {
        &mut state.tools.river.curve
    }
    fn made(id: String, points: Vec<[f32; 2]>, state: &super::State) -> Self {
        let t = &state.tools.river;
        River {
            id,
            points,
            sharp: Vec::new(),
            surface: vec![t.surface],
            width: vec![t.width],
            depth: vec![t.depth],
        }
    }
    fn id(&self) -> &str {
        &self.id
    }
    fn set_id(&mut self, id: String) {
        self.id = id;
    }
    fn points(&self) -> &[[f32; 2]] {
        &self.points
    }
    fn points_mut(&mut self) -> &mut Vec<[f32; 2]> {
        &mut self.points
    }
    fn sharp(&self) -> &[usize] {
        &self.sharp
    }
    fn sharp_mut(&mut self) -> &mut Vec<usize> {
        &mut self.sharp
    }
    fn insert_values(&mut self, at: usize) {
        // `points` already holds the new point: each list is as long, the new value
        // halfway between its neighbours'.
        let n = self.points.len();
        for list in [&mut self.surface, &mut self.width, &mut self.depth] {
            let last = list.last().copied().unwrap_or(0.0);
            list.resize(n - 1, last);
            let before = list[at.saturating_sub(1).min(n - 2)];
            let after = list.get(at).copied().unwrap_or(before);
            list.insert(at, (before + after) / 2.0);
        }
    }
    fn remove_values(&mut self, i: usize) {
        // `points` still holds the point.
        let n = self.points.len();
        for list in [&mut self.surface, &mut self.width, &mut self.depth] {
            let last = list.last().copied().unwrap_or(0.0);
            list.resize(n, last);
            list.remove(i);
        }
    }
}

impl Course for Hill {
    const CLOSED: bool = true;
    const NOUN: &'static str = "hill";
    fn all(curves: &Curves) -> &Vec<Self> {
        &curves.hills
    }
    fn all_mut(curves: &mut Curves) -> &mut Vec<Self> {
        &mut curves.hills
    }
    fn tool(state: &super::State) -> &Tool {
        &state.tools.hill.curve
    }
    fn tool_mut(state: &mut super::State) -> &mut Tool {
        &mut state.tools.hill.curve
    }
    fn made(id: String, points: Vec<[f32; 2]>, state: &super::State) -> Self {
        Hill {
            id,
            points,
            sharp: Vec::new(),
            height: state.tools.hill.height,
            falloff: state.tools.hill.falloff,
        }
    }
    fn id(&self) -> &str {
        &self.id
    }
    fn set_id(&mut self, id: String) {
        self.id = id;
    }
    fn points(&self) -> &[[f32; 2]] {
        &self.points
    }
    fn points_mut(&mut self) -> &mut Vec<[f32; 2]> {
        &mut self.points
    }
    fn sharp(&self) -> &[usize] {
        &self.sharp
    }
    fn sharp_mut(&mut self) -> &mut Vec<usize> {
        &mut self.sharp
    }
}

/// The fewest points one has.
pub fn least<T: Course>() -> usize {
    if T::CLOSED { 3 } else { 2 }
}

/// Its curve, sampled.
pub fn curve_of<T: Course>(c: &T) -> Vec<Sample> {
    outline::sample(c.points(), c.sharp(), T::CLOSED)
}

/// Whether world point (`x`, `z`) lies inside closed curve `curve`.
pub fn inside(curve: &[Sample], x: f64, z: f64) -> bool {
    let n = curve.len();
    let mut inside = false;
    for k in 0..n {
        let (a, b) = (curve[k].p, curve[(k + 1) % n].p);
        if (a[1] > z) != (b[1] > z) {
            let cx = a[0] + (z - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            if x < cx {
                inside = !inside;
            }
        }
    }
    inside
}

/// One change to a curve's points.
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
}

impl Change {
    fn label(&self, noun: &str) -> String {
        match self {
            Change::Move(..) => format!("Move a {noun} point"),
            Change::Insert(..) => format!("Add a {noun} point"),
            Change::Remove(_) => format!("Remove a {noun} point"),
            Change::Sharp(..) => format!("{} corner", capital(noun)),
        }
    }

    /// Does it to `c`, its points through `place` (the mirror's for a twin).
    fn apply<T: Course>(&self, c: &mut T, place: &dyn Fn([f32; 2]) -> [f32; 2]) {
        match self {
            Change::Move(i, p) => {
                if let Some(q) = c.points_mut().get_mut(*i) {
                    *q = place(*p);
                }
            }
            Change::Insert(segment, p) => {
                let at = (segment + 1).min(c.points().len());
                c.points_mut().insert(at, place(*p));
                for s in c.sharp_mut() {
                    if *s >= at {
                        *s += 1;
                    }
                }
                c.insert_values(at);
            }
            Change::Remove(i) => {
                let i = *i;
                if i >= c.points().len() || c.points().len() <= least::<T>() {
                    return;
                }
                c.remove_values(i);
                c.points_mut().remove(i);
                let sharp = c.sharp_mut();
                sharp.retain(|&s| s != i);
                for s in sharp {
                    if *s > i {
                        *s -= 1;
                    }
                }
            }
            Change::Sharp(i, on) => {
                let n = c.points().len();
                let sharp = c.sharp_mut();
                sharp.retain(|&s| s != *i);
                if *on && *i < n {
                    sharp.push(*i);
                    sharp.sort_unstable();
                }
            }
        }
    }
}

fn capital(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The session's map's size in cells (0 without a map).
pub(super) fn size(session: &Session) -> u32 {
    session.map.as_ref().map_or(0, |m| m.size)
}

/// The mirror of point `p` on the session's map.
pub(super) fn mirror(session: &Session) -> impl Fn([f32; 2]) -> [f32; 2] + use<> {
    let (symmetry, size) = (session.blocks.symmetry, size(session));
    move |p| snap(symmetry.point(p, size))
}

/// The twin of curve `index` in the mirror: another whose points are its points mirrored,
/// in order.
pub(super) fn twin(
    points: &[&[[f32; 2]]],
    index: usize,
    place: &dyn Fn([f32; 2]) -> [f32; 2],
) -> Option<usize> {
    let o = points[index];
    points.iter().enumerate().position(|(j, t)| {
        j != index
            && t.len() == o.len()
            && t.iter().zip(o).all(|(a, b)| {
                let m = place(*b);
                (a[0] - m[0]).abs() < 0.03 && (a[1] - m[1]).abs() < 0.03
            })
    })
}

fn twin_of<T: Course>(session: &Session, list: &[T], index: usize) -> Option<usize> {
    if session.blocks.symmetry == Symmetry::None {
        return None;
    }
    let place = mirror(session);
    let points: Vec<&[[f32; 2]]> = list.iter().map(|c| c.points()).collect();
    twin(&points, index, &place)
}

/// An id no river or hill has: `river-1`, `hill-2`, …
fn fresh_id(curves: &Curves, noun: &str) -> String {
    let taken = |id: &str| {
        curves.rivers.iter().any(|r| r.id == id) || curves.hills.iter().any(|h| h.id == id)
    };
    (1..)
        .map(|n| format!("{noun}-{n}"))
        .find(|id| !taken(id))
        .unwrap_or_default()
}

/// The map's curves of `T`, as the view shows them.
fn courses<T: Course>(session: &mut Session) -> Vec<T> {
    super::blocks_seen(session).map_or_else(Vec::new, |b| T::all(&b.curves).clone())
}

/// A new one through `points`, its twin in the mirror too: one undo step, and its id.
pub fn create<T: Course>(
    session: &mut Session,
    points: &[[f32; 2]],
) -> Result<(Option<Edit>, String), String> {
    let place = mirror(session);
    let symmetric = session.blocks.symmetry != Symmetry::None;
    let template = T::made(
        String::new(),
        points.iter().map(|p| snap(*p)).collect(),
        &session.blocks,
    );
    let mut made_id = String::new();
    let edit = super::commit_curves(session, &format!("Draw a {}", T::NOUN), |blocks| {
        let id = fresh_id(&blocks.curves, T::NOUN);
        let mut made = template;
        made.set_id(id.clone());
        T::all_mut(&mut blocks.curves).push(made.clone());
        if symmetric {
            let mut twin = made.clone();
            *twin.points_mut() = made.points().iter().map(|p| place(*p)).collect();
            if twin.points() != made.points() {
                twin.set_id(fresh_id(&blocks.curves, T::NOUN));
                T::all_mut(&mut blocks.curves).push(twin);
            }
        }
        made_id = id;
        Ok(())
    })?;
    Ok((edit, made_id))
}

/// Curve `id` changed by `f` (given the place its points take: snapped, or mirrored for
/// its twin), its twin in the mirror too: one undo step labelled `label`.
pub fn edit<T: Course>(
    session: &mut Session,
    id: &str,
    label: &str,
    f: impl Fn(&mut T, &dyn Fn([f32; 2]) -> [f32; 2]),
) -> Result<Option<Edit>, String> {
    let list = super::blocks_of(session).map_or_else(Vec::new, |b| T::all(&b.curves).clone());
    let index = list
        .iter()
        .position(|c| c.id() == id)
        .ok_or_else(|| format!("No {} {id}", T::NOUN))?;
    let twin = twin_of(session, &list, index);
    let place = mirror(session);
    super::commit_curves(session, label, |blocks| {
        let all = T::all_mut(&mut blocks.curves);
        f(&mut all[index], &snap);
        if let Some(j) = twin {
            f(&mut all[j], &place);
        }
        Ok(())
    })
}

/// Curve `id`'s points changed, its twin's too: one undo step.
pub fn change<T: Course>(
    session: &mut Session,
    id: &str,
    change: Change,
) -> Result<Option<Edit>, String> {
    let label = change.label(T::NOUN);
    edit::<T>(session, id, &label, |c, place| change.apply(c, place))
}

/// Curve `id` taken away (its twin in the mirror too): one undo step.
pub fn remove<T: Course>(session: &mut Session, id: &str) -> Result<Option<Edit>, String> {
    let list = super::blocks_of(session).map_or_else(Vec::new, |b| T::all(&b.curves).clone());
    let index = list
        .iter()
        .position(|c| c.id() == id)
        .ok_or_else(|| format!("No {} {id}", T::NOUN))?;
    let twin_id = twin_of(session, &list, index).map(|j| list[j].id().to_string());
    if T::tool(&session.blocks).selected.as_deref() == Some(id) {
        T::tool_mut(&mut session.blocks).select(None);
    }
    super::commit_curves(session, &format!("Remove a {}", T::NOUN), |blocks| {
        T::all_mut(&mut blocks.curves)
            .retain(|c| c.id() != id && Some(c.id()) != twin_id.as_deref());
        Ok(())
    })
}

/// Records a change's outcome: its step, or why it was refused.
pub fn done<T: Course>(
    session: &mut Session,
    result: Result<Option<Edit>, String>,
    edits: &mut Vec<Edit>,
) {
    let tool = T::tool_mut(&mut session.blocks);
    match result {
        Ok(edit) => {
            edits.extend(edit);
            tool.refused = None;
        }
        Err(why) => tool.refused = Some(why),
    }
}

/// The curve held, when there is one (forgotten once it is gone).
pub fn held<T: Course>(session: &mut Session) -> Option<T> {
    let id = T::tool(&session.blocks).selected.clone()?;
    let found = courses::<T>(session).into_iter().find(|c| c.id() == id);
    if found.is_none() {
        T::tool_mut(&mut session.blocks).select(None);
    }
    found
}

/// A value set by a slider or typed, taken when the gesture ends: a drag let go, a click
/// on the track, a number typed and entered. While the slider is dragged it shows its
/// value, not yet taken, so a gesture is one undo step.
pub(super) fn value(
    ui: &mut egui::Ui,
    name: &str,
    current: f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    suffix: &str,
) -> Option<f32> {
    let id = ui.make_persistent_id(("held value", name));
    let held: Option<f32> = ui.data(|d| d.get_temp(id));
    let mut v = held.unwrap_or(current);
    let response = ui.add(
        egui::Slider::new(&mut v, range)
            .text(name)
            .suffix(suffix)
            .step_by(step)
            .clamping(egui::SliderClamping::Never)
            .update_while_editing(false),
    );
    if response.dragged() {
        ui.data_mut(|d| d.insert_temp(id, v));
        return None;
    }
    ui.data_mut(|d| d.remove::<f32>(id));
    ((response.changed() || held.is_some()) && (v - current).abs() > 1e-4).then_some(v)
}

const GOLD: Color32 = Color32::from_rgb(255, 214, 120);
/// How near on screen a handle or the curve takes a click, pixels.
/// How near a press must be to a point's handle, and to a curve's line, in points
/// (D192), for the curve tools and the Outline tool alike.
pub(super) const HANDLE: f32 = 12.0;
pub(super) const CURVE: f32 = 9.0;

/// How far screen point `p` is from the segment `a`–`b`.
pub(super) fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The tool in the view: draws the curves of its kind, takes clicks, drags and keys.
pub fn show<T: Course>(session: &mut Session, view: &View) -> Vec<Edit> {
    let mut edits = Vec::new();
    let list = courses::<T>(session);
    let on_screen =
        |p: [f32; 2]| (view.to_screen)(Vec3::new(p[0], (view.ground)(p[0], p[1]) + 0.15, p[1]));
    // A curve on the screen: its points with the stretch each lies on.
    let screen_curve = |c: &T| -> Vec<(Pos2, usize)> {
        curve_of(c)
            .iter()
            .filter_map(|s| on_screen([s.p[0] as f32, s.p[1] as f32]).map(|q| (q, s.segment)))
            .collect()
    };
    let pointer = view
        .response
        .hover_pos()
        .or(view.response.interact_pointer_pos());
    let tool = T::tool(&session.blocks).clone();
    let held = tool
        .selected
        .as_ref()
        .and_then(|id| list.iter().position(|c| c.id() == id));
    // A curve's stretch under a screen point, and how near.
    let stretch_of = |c: &T, q: Pos2| -> Option<(usize, f32)> {
        let curve = screen_curve(c);
        let n = curve.len();
        let last = if T::CLOSED { n } else { n.saturating_sub(1) };
        (0..last)
            .map(|k| {
                let (a, b) = (curve[k], curve[(k + 1) % n]);
                (a.1, distance_to_segment(q, a.0, b.0))
            })
            .filter(|(_, d)| *d < CURVE)
            .min_by(|a, b| a.1.total_cmp(&b.1))
    };
    let handle_at = |q: Pos2| -> Option<usize> {
        let c = &list[held?];
        c.points()
            .iter()
            .enumerate()
            .filter_map(|(i, p)| on_screen(*p).map(|s| (i, s.distance(q))))
            .filter(|(_, d)| *d < HANDLE)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    let stretch_at = |q: Pos2| -> Option<usize> { stretch_of(&list[held?], q).map(|s| s.0) };
    // A handle under a screen point: the held curve's first, else the nearest of any
    // other's (a press there takes that curve and its point): (curve, point).
    let any_handle_at = |q: Pos2| -> Option<(usize, usize)> {
        if let (Some(h), Some(i)) = (held, handle_at(q)) {
            return Some((h, i));
        }
        list.iter()
            .enumerate()
            .flat_map(|(k, c)| {
                c.points()
                    .iter()
                    .enumerate()
                    .filter_map(move |(i, p)| on_screen(*p).map(|s| (k, i, s.distance(q))))
            })
            .filter(|(_, _, d)| *d < HANDLE)
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(k, i, _)| (k, i))
    };
    // The curve a click picks: the nearest by its line, else a hill by its area (the last
    // drawn on top): a thin line over a wide area.
    let under = |at: [f32; 2], q: Pos2| -> Option<usize> {
        let by_line = list
            .iter()
            .enumerate()
            .filter_map(|(k, c)| stretch_of(c, q).map(|(_, d)| (k, d)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k);
        by_line.or_else(|| {
            T::CLOSED
                .then(|| {
                    list.iter()
                        .rposition(|c| inside(&curve_of(c), f64::from(at[0]), f64::from(at[1])))
                })
                .flatten()
        })
    };

    // Dragging a handle: the held curve's, or any curve's, which it then holds.
    if view.response.drag_started_by(egui::PointerButton::Primary)
        && tool.drawing.is_empty()
        && !view.dismissing
        && let Some(origin) = view.input.pointer.press_origin()
        && let Some((h, i)) = any_handle_at(origin)
    {
        let id = list[h].id().to_string();
        let t = T::tool_mut(&mut session.blocks);
        if held != Some(h) {
            t.select(Some(id.clone()));
        }
        t.dragging = Some((id, i, list[h].points()[i]));
        t.point = Some(i);
    }
    if let Some((id, i, _)) = T::tool(&session.blocks).dragging.clone() {
        if let Some(at) = view.at {
            T::tool_mut(&mut session.blocks).dragging = Some((id.clone(), i, snap(at)));
        }
        if view.response.drag_stopped_by(egui::PointerButton::Primary)
            || !view.input.pointer.primary_down()
        {
            let to = T::tool_mut(&mut session.blocks)
                .dragging
                .take()
                .map(|d| d.2);
            if let Some(to) = to {
                let result = change::<T>(session, &id, Change::Move(i, to));
                done::<T>(session, result, &mut edits);
            }
        }
    } else if view.response.clicked_by(egui::PointerButton::Primary)
        && !view.dismissing
        && let (Some(at), Some(q)) = (view.at, pointer)
    {
        let size = size(session) as f32;
        let halo = canopy_content::map::MAP_HALO as f32;
        let at = snap(at.map(|v| v.clamp(-halo, size + halo)));
        let t = T::tool(&session.blocks).clone();
        if !t.drawing.is_empty() {
            // Drawing: a hill closes on its first point, a river ends on its last; any
            // other click adds one.
            let end = if T::CLOSED {
                t.drawing.first()
            } else {
                t.drawing.last()
            };
            let near = end.is_some_and(|e| {
                on_screen(*e).is_some_and(|s| s.distance(q) < HANDLE + 3.0)
                    || ((e[0] - at[0]).powi(2) + (e[1] - at[1]).powi(2)).sqrt() < 0.75
            });
            if near && t.drawing.len() >= least::<T>() {
                finish::<T>(session, &mut edits);
            } else if !near || T::CLOSED {
                T::tool_mut(&mut session.blocks).drawing.push(at);
            }
        } else if t.armed || view.input.modifiers.shift {
            let tool = T::tool_mut(&mut session.blocks);
            tool.armed = false;
            tool.select(None);
            tool.drawing = vec![at];
        } else if let Some(h) = held
            && view.input.modifiers.alt
            && let Some(i) = stretch_at(q)
        {
            let id = list[h].id().to_string();
            let result = change::<T>(session, &id, Change::Insert(i, at));
            let ok = result.is_ok();
            done::<T>(session, result, &mut edits);
            if ok {
                T::tool_mut(&mut session.blocks).point = Some(i + 1);
            }
        } else if let Some(i) = held.and(handle_at(q)) {
            T::tool_mut(&mut session.blocks).point = Some(i);
        } else if held.is_some() && stretch_at(q).is_some() {
            T::tool_mut(&mut session.blocks).point = None;
        } else if let Some((k, i)) = any_handle_at(q) {
            // Another curve's point: that curve, held at that point.
            let tool = T::tool_mut(&mut session.blocks);
            tool.select(Some(list[k].id().to_string()));
            tool.point = Some(i);
        } else {
            let tool = T::tool_mut(&mut session.blocks);
            match (under(at, q), held) {
                (Some(k), _) => tool.select(Some(list[k].id().to_string())),
                (None, Some(_)) => tool.select(None),
                (None, None) => tool.drawing = vec![at],
            }
        }
    }
    // What a press where the pointer is would take, shown before it is pressed.
    let hover = match (pointer, view.at) {
        (Some(q), Some(at))
            if T::tool(&session.blocks).dragging.is_none()
                && T::tool(&session.blocks).drawing.is_empty() =>
        {
            any_handle_at(q)
                .map(|(k, i)| (k, Some(i)))
                .or_else(|| held.filter(|_| stretch_at(q).is_some()).map(|h| (h, None)))
                .or_else(|| under(at, q).map(|k| (k, None)))
        }
        _ => None,
    };
    T::tool_mut(&mut session.blocks).hover = hover.map(|(k, i)| (list[k].id().to_string(), i));

    // Keys.
    if view.keys {
        let t = T::tool(&session.blocks).clone();
        if view.input.key_pressed(egui::Key::Enter) && t.drawing.len() >= least::<T>() {
            finish::<T>(session, &mut edits);
        } else if view.input.key_pressed(egui::Key::Escape) {
            let tool = T::tool_mut(&mut session.blocks);
            if !tool.drawing.is_empty() || tool.armed {
                tool.drawing.clear();
                tool.armed = false;
            } else {
                tool.select(None);
            }
        } else if (view.input.key_pressed(egui::Key::Delete)
            || view.input.key_pressed(egui::Key::Backspace))
            && let Some(id) = t.selected.clone()
        {
            let points = held.map_or(0, |h| list[h].points().len());
            let result = match t.point {
                Some(i) if points > least::<T>() => {
                    T::tool_mut(&mut session.blocks).point = None;
                    change::<T>(session, &id, Change::Remove(i))
                }
                _ => remove::<T>(session, &id),
            };
            done::<T>(session, result, &mut edits);
        }
    }

    // Drawn: every curve of its kind thin, the held one in gold with its handles; the one
    // being drawn up to the pointer.
    let tool = T::tool(&session.blocks).clone();
    let list = courses::<T>(session);
    for c in &list {
        let mut c = c.clone();
        let selected = tool.selected.as_deref() == Some(c.id());
        if let Some((id, i, p)) = &tool.dragging
            && id == c.id()
            && let Some(q) = c.points_mut().get_mut(*i)
        {
            *q = *p;
        }
        let curve = screen_curve(&c);
        if curve.len() < 2 {
            continue;
        }
        let mut points: Vec<Pos2> = curve.iter().map(|s| s.0).collect();
        if T::CLOSED {
            points.push(points[0]);
        }
        // The curve under the pointer brighter, with its points: what a click takes.
        let hovered = tool.hover.as_ref().filter(|(id, _)| id == c.id());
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
            && let Some(q) = c.points().get(*i).and_then(|p| on_screen(*p))
        {
            view.painter.circle_stroke(
                q,
                8.0,
                Stroke::new(1.5, if selected { GOLD } else { color }),
            );
        }
        if !selected && hovered.is_none() {
            continue;
        }
        for (i, p) in c.points().iter().enumerate() {
            let Some(q) = on_screen(*p) else {
                continue;
            };
            let fill = if selected && tool.point == Some(i) {
                GOLD
            } else {
                PANEL
            };
            let stroke = Stroke::new(1.5, if selected { GOLD } else { color });
            if c.sharp().contains(&i) {
                let r = egui::Rect::from_center_size(q, egui::vec2(9.0, 9.0));
                view.painter
                    .rect(r, 1, fill, stroke, egui::StrokeKind::Middle);
            } else {
                view.painter.circle(q, 4.5, fill, stroke);
            }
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
        let ends = tool.drawing.len();
        for (k, q) in points.iter().take(ends).enumerate() {
            let end = if T::CLOSED { k == 0 } else { k + 1 == ends };
            let r = if end { 6.0 } else { 4.0 };
            view.painter.circle(*q, r, PANEL, Stroke::new(1.5, GOLD));
        }
    }
    edits
}

/// The curve being drawn made, held: one undo step.
fn finish<T: Course>(session: &mut Session, edits: &mut Vec<Edit>) {
    let points = std::mem::take(&mut T::tool_mut(&mut session.blocks).drawing);
    match create::<T>(session, &points) {
        Ok((edit, id)) => {
            edits.extend(edit);
            let tool = T::tool_mut(&mut session.blocks);
            tool.select(Some(id));
            tool.refused = None;
        }
        Err(why) => T::tool_mut(&mut session.blocks).refused = Some(why),
    }
}

/// The panel's opening: New while nothing is held, what drawing does while one is drawn.
/// Whether a curve is held.
pub fn panel_head<T: Course>(ui: &mut egui::Ui, session: &mut Session) -> Option<T> {
    use super::strip::note;
    let held = held::<T>(session);
    let tool = T::tool(&session.blocks).clone();
    let noun = T::NOUN;
    if !tool.drawing.is_empty() {
        note(
            ui,
            if T::CLOSED {
                "Click to add points; the first point or Enter closes. Escape cancels."
            } else {
                "Click to add points; the last point again or Enter ends. Escape cancels."
            },
        );
    } else if held.is_none() {
        ui.add_space(6.0);
        let new = ui.selectable_label(tool.armed, format!("New {noun}"));
        if new.clicked() {
            T::tool_mut(&mut session.blocks).armed = !tool.armed;
        }
        note(
            ui,
            &format!(
                "Click open ground to start a {noun}, Shift-click anywhere. Click one to select it."
            ),
        );
    }
    held
}

/// The panel's end: the held point's corner, removing the curve, and the last refusal.
pub fn panel_tail<T: Course>(
    ui: &mut egui::Ui,
    session: &mut Session,
    held: Option<&T>,
    edits: &mut Vec<Edit>,
) {
    use super::strip::{note, section};
    if let Some(c) = held {
        let point = T::tool(&session.blocks)
            .point
            .filter(|&i| i < c.points().len());
        if let Some(i) = point {
            let mut sharp = c.sharp().contains(&i);
            if ui.checkbox(&mut sharp, "Sharp corner").changed() {
                let result = change::<T>(session, c.id(), Change::Sharp(i, sharp));
                done::<T>(session, result, edits);
            }
        }
        section(ui, &capital(T::NOUN));
        if ui.button(format!("Remove {}", T::NOUN)).clicked() {
            let result = remove::<T>(session, c.id());
            done::<T>(session, result, edits);
        }
        note(
            ui,
            "Drag points · Alt-click the curve adds one · Delete removes the point or the whole.",
        );
    }
    if let Some(why) = &T::tool(&session.blocks).refused {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(why)
                .size(11.5)
                .color(Color32::from_rgb(240, 90, 80)),
        );
    }
}

/// A curve tool (River, Hill) in the view: it takes its own clicks and drags.
pub struct Hooks<T>(std::marker::PhantomData<T>);

pub(super) const RIVERS: Hooks<canopy_content::map::curves::River> =
    Hooks(std::marker::PhantomData);
pub(super) const HILLS: Hooks<canopy_content::map::curves::Hill> = Hooks(std::marker::PhantomData);

impl<T: Course + Sync> super::Tool for Hooks<T> {
    fn clicks(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        pass: &mut super::frame::Pass,
    ) {
        pass.edits
            .extend(super::outlines::in_view(session, f, show::<T>));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn river() -> River {
        River {
            id: "river-1".into(),
            points: vec![[10.0, 10.0], [30.0, 10.0], [50.0, 10.0]],
            sharp: vec![2],
            surface: vec![6.0, 4.0],
            width: vec![6.0],
            depth: vec![1.5],
        }
    }

    /// A point added or taken away keeps each point's surface, width and depth with it,
    /// and the corners with their points.
    #[test]
    fn a_river_point_keeps_its_values() {
        let mut r = river();
        Change::Insert(0, [20.0, 12.0]).apply(&mut r, &snap);
        assert_eq!(r.points.len(), 4);
        assert_eq!(r.surface, vec![6.0, 5.0, 4.0, 4.0]);
        assert_eq!(r.width, vec![6.0; 4]);
        assert_eq!(r.sharp, vec![3]);
        Change::Remove(1).apply(&mut r, &snap);
        assert_eq!(r.surface, vec![6.0, 4.0, 4.0]);
        assert_eq!(r.sharp, vec![2]);
        // Never fewer than an open curve's two.
        Change::Remove(0).apply(&mut r, &snap);
        Change::Remove(0).apply(&mut r, &snap);
        assert_eq!(r.points.len(), 2);
    }

    /// A twin is found by its mirrored points, and a change done to both keeps them twins.
    #[test]
    fn a_change_keeps_the_mirror_twin_in_step() {
        let place = |p: [f32; 2]| snap(Symmetry::MirrorX.point(p, 128));
        let a = river();
        let mut b = river();
        b.id = "river-2".into();
        b.points = a.points.iter().map(|p| place(*p)).collect();
        let mut list = vec![a, b];
        let points = |l: &[River]| l.iter().map(|r| r.points.clone()).collect::<Vec<_>>();
        let twin_in = |l: &[River]| {
            let p = points(l);
            let refs: Vec<&[[f32; 2]]> = p.iter().map(|v| v.as_slice()).collect();
            twin(&refs, 0, &place)
        };
        assert_eq!(twin_in(&list), Some(1));
        for change in [
            Change::Move(1, [33.25, 8.5]),
            Change::Insert(1, [40.0, 14.0]),
            Change::Sharp(0, true),
        ] {
            change.apply(&mut list[0], &snap);
            change.apply(&mut list[1], &place);
            assert_eq!(twin_in(&list), Some(1), "{change:?}");
        }
    }
}
