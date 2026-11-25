//! The Patch tool in the view and the panel: the brushed outline as it will be, picking,
//! moving and drawing the patches, its hooks, and its settings.

use super::*;
use crate::map::Session;
use crate::map::tools::Picked;
use crate::map::view::Docs;
use crate::tabs::Edit;
use crate::world::scatter::Ground;
use crate::world::strip::{note, section, segment};
use canopy_content::Content;
use canopy_content::map::{Patch, UtcMap};
use canopy_render::environment::BiomeConfig;
use egui::{Color32, Pos2, Stroke as Line, Ui};
use glam::Vec3;
use std::f32::consts::TAU;

/// The Patch tool as the panel sets it.
#[derive(Debug, Clone)]
pub struct Tool {
    /// The recipe new patches are made of (and the picker shows).
    pub recipe: String,
    /// New patches' density.
    pub density: f32,
    /// The brush's radius, metres.
    pub radius: f32,
    /// The seed the next new patch takes.
    pub seed: u64,
    /// The patch it holds: strokes paint onto it, its handle moves it, Delete deletes it.
    pub selected: Option<String>,
    /// The recipes the panel offers (id, name), and the content they were read from.
    pub recipes: Vec<(String, String)>,
    pub recipes_source: usize,
    /// What the last step said.
    pub note: Option<String>,
    /// The drag under way moves the selected patch (it began on its handle).
    pub moving: bool,
    /// The tool was the Patch tool last frame: picking it turns to the dressed world.
    pub entered: bool,
    /// The map's biome as its look reads it (its soils and detail sets), whatever the
    /// view shows.
    pub biome: Option<std::sync::Arc<BiomeConfig>>,
    /// The stroke under way as the view last showed it.
    pub(super) preview: Option<(PreviewKey, Shown)>,
    /// How long the last patch took to make, milliseconds: a slow one is shown as its
    /// outline only until the stroke ends.
    pub(super) took: f32,
}

impl Default for Tool {
    fn default() -> Self {
        Self {
            recipe: String::new(),
            density: 1.0,
            radius: 8.0,
            seed: 1,
            selected: None,
            recipes: Vec::new(),
            recipes_source: 0,
            note: None,
            moving: false,
            entered: false,
            biome: None,
            preview: None,
            took: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct PreviewKey {
    pub(super) points: usize,
    pub(super) last: [i32; 2],
    pub(super) cut: bool,
    pub(super) moving: bool,
    pub(super) selected: Option<String>,
}

/// What the view shows of a stroke under way: the outline it makes, its pieces (x, z,
/// footprint) when they are quick to make.
#[derive(Debug, Clone, Default)]
pub struct Shown {
    pub rings: Rings,
    pub pieces: Vec<[f32; 3]>,
}

/// The recipes of `content` as the panel offers them.
pub fn recipes(content: &Content) -> Vec<(String, String)> {
    content
        .patches
        .values()
        .map(|r| (r.id.clone(), r.name.clone()))
        .collect()
}

/// The patch held, from the map.
pub(super) fn held(session: &Session) -> Option<&Patch> {
    held_on(session.map.as_ref()?, &session.blocks.tools.patch)
}

/// The patch `tool` holds on `map`.
pub(super) fn held_on<'a>(map: &'a UtcMap, tool: &Tool) -> Option<&'a Patch> {
    let id = tool.selected.as_ref()?;
    map.authoring.patches.iter().find(|p| &p.id == id)
}

/// The recipe new patches take: the chosen one, or the first.
pub(super) fn chosen_recipe(tool: &Tool) -> Option<String> {
    tool.recipes
        .iter()
        .find(|(id, _)| *id == tool.recipe)
        .or(tool.recipes.first())
        .map(|(id, _)| id.clone())
}

/// How far the handle reaches round the pole, metres.
pub(super) fn handle_radius(rings: &Rings) -> f32 {
    bounds(rings).map_or(2.0, |b| {
        ((b[2] - b[0]).max(b[3] - b[1]) * 0.04).clamp(1.5, 5.0)
    })
}

/// Whether a drag from `at` takes hold of the held patch's handle (and so moves it).
pub fn on_handle(session: &Session, at: [f32; 2]) -> bool {
    held(session).is_some_and(|p| {
        let rings = rings_of(p);
        pole(&rings)
            .is_some_and(|q| (q[0] - at[0]).hypot(q[1] - at[1]) <= handle_radius(&rings) * 1.3)
    })
}

/// The patch at (`x`, `z`): the last whose outline holds it, else the one whose piece
/// stands nearest within a metre and a half.
pub fn under(map: &UtcMap, x: f32, z: f32) -> Option<String> {
    if let Some(p) = map
        .authoring
        .patches
        .iter()
        .rev()
        .find(|p| inside(&rings_of(p), x, z))
    {
        return Some(p.id.clone());
    }
    map.authoring
        .objects
        .iter()
        .filter(|o| o.patch.is_some())
        .map(|o| ((o.x as f32 - x).hypot(o.z as f32 - z), o))
        .filter(|(d, _)| *d <= 1.5)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .and_then(|(_, o)| o.patch.clone())
}

/// The outline a stroke along `path` makes: the held patch's moved (a drag from its
/// handle), or painted onto (`cut`: cut from), or a new one.
pub(super) fn stroked(map: &UtcMap, tool: &Tool, path: &[[f32; 2]], cut: bool) -> Option<Rings> {
    let before = held_on(map, tool).map(rings_of);
    if tool.moving {
        let (a, b) = (path.first()?, path.last()?);
        let (dx, dz) = ((b[0] - a[0]).round(), (b[1] - a[1]).round());
        return Some(moved(&before?, dx, dz));
    }
    match before {
        Some(rings) => Some(brushed(&rings, path, tool.radius, cut)),
        None if cut => None,
        None => Some(brushed(&Vec::new(), path, tool.radius, false)),
    }
}

/// The patch a stroke makes, on the session's map: the held one changed, or a new one.
pub(super) fn stroke_patch(map: &UtcMap, tool: &Tool, rings: &Rings) -> Option<Patch> {
    Some(match held_on(map, tool) {
        Some(p) => Patch {
            outline: outline_of(rings),
            ..p.clone()
        },
        None => Patch {
            id: next_id(map),
            recipe: chosen_recipe(tool)?,
            seed: tool.seed,
            density: f64::from(tool.density),
            outline: outline_of(rings),
            painted: Vec::new(),
        },
    })
}

/// What the view shows of the stroke along `path` on `map`: worked out again only when
/// it grows.
pub fn show(
    map: &UtcMap,
    tool: &mut Tool,
    content: Option<&Content>,
    path: &[[f32; 2]],
    cut: bool,
) -> Shown {
    let key = PreviewKey {
        points: path.len(),
        last: path
            .last()
            .map_or([0, 0], |p| [(p[0] * 2.0) as i32, (p[1] * 2.0) as i32]),
        cut,
        moving: tool.moving,
        selected: tool.selected.clone(),
    };
    if let Some((k, shown)) = &tool.preview
        && *k == key
    {
        return shown.clone();
    }
    let rings = stroked(map, tool, path, cut).unwrap_or_default();
    let quick = tool.took < LIVE;
    let made = (|| {
        if !quick || rings.is_empty() {
            return None;
        }
        let content = content?;
        let patch = stroke_patch(map, tool, &rings)?;
        let recipe = content.patches.get(&patch.recipe)?;
        let ground = Ground::of_where(map, content, |o| {
            o.patch.as_deref() != Some(patch.id.as_str())
        })
        .ok()?;
        let started = std::time::Instant::now();
        let made = make(&ground, content, &[], recipe, &patch);
        Some((made, started.elapsed().as_secs_f32() * 1000.0))
    })();
    let mut pieces = Vec::new();
    if let Some((made, took)) = made {
        tool.took = took;
        pieces = made.pieces.iter().map(|p| [p.x, p.z, p.radius]).collect();
    }
    let shown = Shown { rings, pieces };
    tool.preview = Some((key, shown.clone()));
    shown
}

/// The session's map's biome: as its look reads it, else the scene's.
pub(super) fn biome_of(session: &Session) -> Option<BiomeConfig> {
    match &session.blocks.tools.patch.biome {
        Some(biome) => Some(BiomeConfig::clone(biome)),
        None => session.scene.as_ref().map(|s| s.light.biome.clone()),
    }
}

/// Ends the stroke along `path`: a click picks the patch under it (or none), a drag
/// paints, cuts or moves; a step when it changed the map.
pub fn finish(
    session: &mut Session,
    content: &Content,
    docs: &Docs,
    path: &[[f32; 2]],
    cut: bool,
) -> Option<Edit> {
    session.blocks.tools.patch.preview = None;
    let moving = std::mem::take(&mut session.blocks.tools.patch.moving);
    if path.len() < 2 && !moving {
        let at = path.first()?;
        let picked = under(session.map.as_ref()?, at[0], at[1]);
        select(session, picked);
        return None;
    }
    session.blocks.tools.patch.moving = moving;
    let rings = stroked(
        session.map.as_ref()?,
        &session.blocks.tools.patch,
        path,
        cut,
    );
    session.blocks.tools.patch.moving = false;
    let rings = rings?;
    let mut after = session.map.as_ref()?.authoring.patches.clone();
    let before = held(session).cloned();
    let (label, id) = match (before.as_ref(), rings.is_empty()) {
        (Some(p), true) => {
            after.retain(|q| q.id != p.id);
            ("Delete patch", p.id.clone())
        }
        (Some(p), false) => {
            let changed = stroke_patch(session.map.as_ref()?, &session.blocks.tools.patch, &rings)?;
            if changed == *p {
                return None;
            }
            let label = if moving {
                "Move patch"
            } else if cut {
                "Cut patch"
            } else {
                "Paint patch"
            };
            let id = p.id.clone();
            if let Some(slot) = after.iter_mut().find(|q| q.id == id) {
                *slot = changed;
            }
            (label, id)
        }
        (None, true) => return None,
        (None, false) => {
            let patch = stroke_patch(session.map.as_ref()?, &session.blocks.tools.patch, &rings)?;
            let id = patch.id.clone();
            after.push(patch);
            session.blocks.tools.patch.seed = session.blocks.tools.patch.seed.wrapping_add(1);
            ("New patch", id)
        }
    };
    let biome = biome_of(session);
    let deleted = !after.iter().any(|p| p.id == id);
    match step(
        session,
        content,
        docs,
        biome.as_ref(),
        after,
        std::slice::from_ref(&id),
        label,
    ) {
        Ok((edit, report)) => {
            session.blocks.tools.patch.took = report.ms;
            session.blocks.tools.patch.note = Some(report.said());
            session.blocks.tools.patch.selected = (!deleted).then_some(id);
            Some(edit)
        }
        Err(why) => {
            session.blocks.tools.patch.note = Some(why);
            None
        }
    }
}

/// Holds `id` (none: lets go), the panel's density following it.
pub fn select(session: &mut Session, id: Option<String>) {
    let tool = &mut session.blocks.tools.patch;
    tool.selected = id;
    tool.note = None;
    if let Some(p) = held(session) {
        let (density, recipe) = (p.density as f32, p.recipe.clone());
        let tool = &mut session.blocks.tools.patch;
        tool.density = density;
        tool.recipe = recipe;
    }
}

/// The step that deletes the held patch and everything it made.
pub fn delete(session: &mut Session, content: &Content, docs: &Docs) -> Option<Edit> {
    let id = held(session)?.id.clone();
    let mut after = session.map.as_ref()?.authoring.patches.clone();
    after.retain(|p| p.id != id);
    let biome = biome_of(session);
    let (edit, _) = step(
        session,
        content,
        docs,
        biome.as_ref(),
        after,
        &[],
        "Delete patch",
    )
    .ok()?;
    session.blocks.tools.patch.selected = None;
    session.blocks.tools.patch.note = None;
    Some(edit)
}

/// The step that makes the held patch again with `change` applied (recipe, density,
/// seed).
pub(super) fn change(
    session: &mut Session,
    content: &Content,
    docs: &Docs,
    label: &str,
    change: impl FnOnce(&mut Patch),
) -> Option<Edit> {
    let mut patch = held(session)?.clone();
    change(&mut patch);
    let id = patch.id.clone();
    let mut after = session.map.as_ref()?.authoring.patches.clone();
    if let Some(slot) = after.iter_mut().find(|p| p.id == id) {
        if *slot == patch {
            return None;
        }
        *slot = patch;
    }
    let biome = biome_of(session);
    match step(session, content, docs, biome.as_ref(), after, &[id], label) {
        Ok((edit, report)) => {
            session.blocks.tools.patch.took = report.ms;
            session.blocks.tools.patch.note = Some(report.said());
            Some(edit)
        }
        Err(why) => {
            session.blocks.tools.patch.note = Some(why);
            None
        }
    }
}

/// What Select picked, unless it is a patch's piece: then the Patch tool takes the
/// patch, whole (Alt keeps the piece alone, as plain scenery to nudge).
pub fn claim(
    session: &mut Session,
    picked: Option<(Picked, String)>,
    alone: bool,
) -> Option<(Picked, String)> {
    let (Some((Picked::Object, id)), false) = (&picked, alone) else {
        return picked;
    };
    let patch = session
        .map
        .as_ref()?
        .authoring
        .objects
        .iter()
        .find(|o| &o.id == id)
        .and_then(|o| o.patch.clone());
    let Some(patch) = patch else {
        return picked;
    };
    crate::world::toolbar::enter_sub(&mut session.blocks, crate::world::toolbar::Sub::Patch);
    select(session, Some(patch));
    None
}

/// Draws the map's patches while the tool is the Patch tool: each outline, the held one
/// bright with its handle; a stroke under way as it will be.
pub fn draw(
    painter: &egui::Painter,
    session: &Session,
    project: &dyn Fn(Vec3) -> Option<Pos2>,
    ground: &dyn Fn(f32, f32) -> f32,
    shown: Option<&Shown>,
) {
    let Some(map) = session.map.as_ref() else {
        return;
    };
    let held_id = session.blocks.tools.patch.selected.as_deref();
    let outline = |rings: &Rings, color: Color32, width: f32| {
        for ring in rings {
            // Each edge followed over the ground a metre at a time.
            let mut points = Vec::new();
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let steps = ((b[0] - a[0]).hypot(b[1] - a[1]).ceil() as usize).clamp(1, 64);
                for s in 0..steps {
                    let t = s as f32 / steps as f32;
                    let (x, z) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                    points.extend(project(Vec3::new(x, ground(x, z) + 0.15, z)));
                }
            }
            points.extend(points.first().copied());
            if points.len() > 2 {
                painter.add(egui::Shape::line(points, Line::new(width, color)));
            }
        }
    };
    let ring = |x: f32, z: f32, r: f32, color: Color32, width: f32| {
        let points: Vec<Pos2> = (0..=24)
            .filter_map(|k| {
                let a = k as f32 / 24.0 * TAU;
                let (px, pz) = (x + a.cos() * r, z + a.sin() * r);
                project(Vec3::new(px, ground(px, pz) + 0.12, pz))
            })
            .collect();
        if points.len() > 2 {
            painter.add(egui::Shape::line(points, Line::new(width, color)));
        }
    };
    let gold = Color32::from_rgb(255, 214, 120);
    for p in &map.authoring.patches {
        let rings = rings_of(p);
        if Some(p.id.as_str()) == held_id {
            if shown.is_none() {
                outline(&rings, gold, 2.0);
                if let Some(q) = pole(&rings) {
                    let r = handle_radius(&rings);
                    ring(q[0], q[1], r, gold, 2.0);
                    ring(q[0], q[1], r * 0.35, gold, 2.0);
                }
            }
        } else {
            outline(&rings, Color32::from_white_alpha(90), 1.2);
        }
    }
    if let Some(shown) = shown {
        outline(&shown.rings, gold, 2.0);
        let green = Color32::from_rgb(140, 220, 120);
        for [x, z, r] in &shown.pieces {
            ring(*x, *z, r.max(0.3), green, 1.0);
        }
    }
}

/// The Patch tool's panel: the brush, the recipes as a gallery of their previews, and the
/// held patch's density and seed (each change makes it again), its counts, Reroll and
/// Delete.
pub fn panel(
    ui: &mut Ui,
    session: &mut Session,
    content: Option<&Content>,
    docs: Option<&Docs>,
    edits: &mut Vec<Edit>,
) {
    crate::world::strip::heading(ui, "Foliage", "Patch");
    if session.blocks.tools.patch.recipes.is_empty() {
        note(ui, "No patch recipes: add one in landscape/patches.");
        return;
    }
    section(ui, "Brush   [ ]");
    crate::world::PATCH.slider(ui, &mut session.blocks);
    let tool = &mut session.blocks.tools.patch;
    let density = ui
        .add(
            egui::Slider::new(&mut tool.density, 0.1..=3.0)
                .step_by(0.05)
                .suffix("×")
                .text("Density"),
        )
        .on_hover_text("How full the patch is, against its recipe's own");
    section(ui, "Recipe");
    let current = chosen_recipe(tool).unwrap_or_default();
    let recipes = tool.recipes.clone();
    let palette = &mut session.blocks.caches.palette;
    let picked = crate::world::gallery::grid(ui, "patch-recipes", &recipes, |ui, (id, name), w| {
        crate::world::gallery::tile(ui, w, name, None, None, *id == current, true, |ui, r| {
            let key = crate::previews::patch(id);
            if !crate::world::gallery::image(ui, r, palette.preview(ui.ctx(), &key)) {
                crate::world::gallery::sign(ui, r, crate::icons::Icon::Patch);
            }
        })
        .clicked()
    })
    .map(|i| recipes[i].0.clone())
    .filter(|id| *id != current);
    let density_done = density.drag_stopped() || (density.changed() && !density.dragged());
    let held = held(session).cloned();
    let mut reroll = false;
    let mut remove = false;
    let mut let_go = false;
    if let Some(p) = &held {
        section(ui, &format!("Patch {}", p.id));
        let map = session.map.as_ref();
        let pieces = map.map_or(0, |m| {
            m.authoring
                .objects
                .iter()
                .filter(|o| o.patch.as_deref() == Some(p.id.as_str()))
                .count()
        });
        let details = map.map_or(0, |m| {
            m.authoring
                .details
                .iter()
                .filter(|d| d.patch.as_deref() == Some(p.id.as_str()))
                .count()
        });
        note(
            ui,
            &format!(
                "{:.0} m² · {pieces} pieces · {details} ground details · seed {}",
                area(&rings_of(p)),
                p.seed
            ),
        );
        ui.horizontal_wrapped(|ui| {
            reroll = segment(ui, false, "Reroll");
            remove = segment(ui, false, "Delete");
            let_go = segment(ui, false, "New patch");
        });
    }
    if let Some(said) = &session.blocks.tools.patch.note {
        note(ui, said);
    }
    note(
        ui,
        if held.is_some() {
            "Drag paints onto it · Shift cuts · drag its handle to move it · Delete removes it."
        } else {
            "Drag to paint a patch · click one to pick it."
        },
    );
    if !matches!(
        session.blocks.view,
        crate::world::View::Generated | crate::world::View::Split
    ) {
        note(ui, "Its pieces show in the Generated view.");
    }
    note(ui, "Shift U");
    if let Some(id) = &picked {
        session.blocks.tools.patch.recipe = id.clone();
    }
    if let_go {
        select(session, None);
    }
    let (Some(content), Some(docs), Some(_)) = (content, docs, held) else {
        return;
    };
    let density = session.blocks.tools.patch.density;
    let edit = if remove {
        delete(session, content, docs)
    } else if reroll {
        change(session, content, docs, "Reroll patch", |p| {
            p.seed = p.seed.wrapping_add(1)
        })
    } else if let Some(recipe) = picked {
        change(session, content, docs, "Patch recipe", |p| {
            p.recipe = recipe
        })
    } else if density_done {
        change(session, content, docs, "Patch density", |p| {
            p.density = centimetres(density)
        })
    } else {
        None
    };
    edits.extend(edit);
}

/// The Patch tool in the view: a drag paints, cuts or moves the held patch (or makes a
/// new one), a click picks one; every patch's outline drawn, Delete and Escape on the
/// held one.
pub(in crate::world) struct Hooks;

impl crate::world::Tool for Hooks {
    fn hover(
        &self,
        session: &mut Session,
        f: &crate::world::frame::Frame,
        _pass: &mut crate::world::frame::Pass,
        _op: &mut crate::world::BlockOp,
        _c: (i32, i32),
        p: Vec3,
    ) {
        if let Some(map) = session.map.as_ref() {
            f.ring(map, p, f.radius, Color32::from_white_alpha(200));
        }
    }

    /// The brush where it is (not while the patch moves), and the outline the stroke
    /// makes with its pieces where they are quick to make.
    fn drag(
        &self,
        session: &mut Session,
        f: &crate::world::frame::Frame,
        pass: &mut crate::world::frame::Pass,
        op: &crate::world::BlockOp,
        _drag: &crate::world::Drag,
        p: Vec3,
    ) {
        let Some(map) = session.map.as_ref() else {
            return;
        };
        if !session.blocks.tools.patch.moving {
            f.ring(map, p, f.radius, Color32::from_white_alpha(200));
        }
        pass.patch = Some(show(
            map,
            &mut session.blocks.tools.patch,
            f.content,
            &op.path,
            f.shift,
        ));
    }

    /// A drag from the held patch's handle moves it.
    fn begin(
        &self,
        session: &mut Session,
        _f: &crate::world::frame::Frame,
        _origin: Option<Pos2>,
        p: Vec3,
    ) -> Option<f32> {
        session.blocks.tools.patch.moving = on_handle(session, [p.x, p.z]);
        None
    }

    fn finish(
        &self,
        session: &mut Session,
        f: &crate::world::frame::Frame,
        pass: &mut crate::world::frame::Pass,
        op: crate::world::BlockOp,
        _grabbed: bool,
    ) {
        if let (Some(content), Some(docs)) = (f.content, f.docs) {
            pass.edits
                .extend(finish(session, content, docs, &op.path, f.shift));
        }
    }

    fn overlay(
        &self,
        session: &mut Session,
        f: &crate::world::frame::Frame,
        pass: &mut crate::world::frame::Pass,
    ) {
        let Some(map) = session.map.as_ref() else {
            return;
        };
        let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
        draw(
            &f.painter,
            session,
            &|q| f.project(q),
            &ground,
            pass.patch.as_ref(),
        );
        if !f.keys() {
            return;
        }
        if f.input.key_pressed(egui::Key::Escape) {
            select(session, None);
        } else if (f.input.key_pressed(egui::Key::Delete)
            || f.input.key_pressed(egui::Key::Backspace))
            && let (Some(content), Some(docs)) = (f.content, f.docs)
        {
            pass.edits.extend(delete(session, content, docs));
        }
    }
}
