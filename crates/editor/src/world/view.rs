//! The block editor's view, frame by frame: the map pane (or Layout's sheet, or both
//! split), the camera and the view's keys, then the current tool's hooks ([`super::Tool`],
//! from its row of [`super::TOOLS`]) for the pointer, and the overlays every tool shares.

use super::frame::{Frame, Pass};
use super::*;
use crate::map::Session;
use crate::map::view::{Out, matrices, navigate, pick, project};
use crate::theme::*;
use canopy_content::map::blocks::BlockKind;
use egui::{Color32, Rect, RichText, Sense, Stroke as Line, Ui, pos2};
use glam::Vec3;

/// What the Ground textures window (D172) needs: the editor's lab, and the map's biome
/// document as the store holds it.
pub struct Ground<'a> {
    pub lab: &'a mut crate::ground::Lab,
    pub document: Option<&'a serde_json::Value>,
}

/// The panes of the view: the one worked in, and both when split.
struct Panes {
    full: Rect,
    rect: Rect,
    split: Option<(Rect, Rect)>,
    /// The pane worked in shows Layout's sheet: the tools work through its projection.
    plan_mode: bool,
    sheet: Rect,
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&crate::map::view::Docs>,
    texture: Option<egui::TextureId>,
    texture_generated: Option<egui::TextureId>,
    package: Option<&std::path::Path>,
    textures: Ground<'_>,
) -> Out {
    let mut out = Out::default();
    let held = session.blocks.selection.items.clone();
    // A click that closes an open picker does nothing else on the map.
    if ui.input(|i| i.pointer.any_pressed()) {
        session.blocks.requests.dismissing = egui::Popup::is_any_open(ui.ctx());
    }
    // The toolbar's category follows the tool, however it was picked; the view follows
    // the mode.
    toolbar::reconcile(&mut session.blocks);
    if session.blocks.settle_view() {
        session.stale = true;
    }
    panel(ui, session, content, docs, package, &mut out);
    out.preview = std::mem::take(&mut session.blocks.requests.write_picture);
    session.overlay = Default::default();
    let spec = session.blocks.tool.spec();
    let terrain = match content {
        Some(content) if spec.checks => {
            let _span = tracing::info_span!("map_sim_terrain").entered();
            sim_terrain(session, content)
        }
        _ => None,
    };
    let full = ui.available_rect_before_wrap();
    let mut response = ui.allocate_rect(full, Sense::click_and_drag());
    ui.painter_at(full).rect_filled(full, 0, RAISED);
    session.blocks.reference.restore(&session.root);
    let panes = panes(session, &response, full);
    let rect = panes.rect;
    let painter = ui.painter_at(rect);
    if session.map.is_none() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Loading the map…",
            egui::FontId::proportional(12.0),
            FAINT,
        );
        return out;
    }
    let layout_mode = session.blocks.mode == toolbar::Mode::Layout;
    let mirror_from = draw_scene(ui, session, &panes, texture, texture_generated, &mut out);
    let Some(map) = session.map.as_ref() else {
        return out;
    };
    let map_size = map.size;
    // Looking through a saved camera: the view stands where it does (while it lasts).
    if let Some((id, before)) = session.blocks.looking.clone() {
        match cameras::find(map, &id) {
            Some((_, c)) => session.camera = cameras::look_through(map, c),
            None => {
                session.camera = before;
                session.blocks.looking = None;
            }
        }
    }
    let input = ui.input(|i| i.clone());
    // With a selection, the arrows nudge it (below) instead of moving the camera.
    let nudging =
        session.blocks.tool == BlockTool::Select && !session.blocks.selection.items.is_empty();
    // Layout's map sheet, under everything the tools draw; Space and a left drag pan it,
    // and the tools leave that drag alone.
    if layout_mode {
        let panning = layout::navigate(
            &input,
            &response,
            panes.sheet,
            &mut session.blocks.layout,
            map_size,
            !nudging,
            panes.plan_mode,
        );
        if panning {
            use egui::response::Flags;
            response.flags.remove(
                Flags::CLICKED | Flags::DRAG_STARTED | Flags::DRAGGED | Flags::DRAG_STOPPED,
            );
        }
        layout::draw(
            ui.ctx(),
            &ui.painter_at(panes.sheet),
            session,
            content,
            panes.sheet,
        );
    }
    let Some(map) = session.map.as_ref() else {
        return out;
    };
    let ground =
        crate::map::tools::ground_at(map, session.camera.focus[0], session.camera.focus[1]);
    let plan = panes.plan_mode.then_some(session.blocks.layout.plan);
    let (eye, view_projection) = match plan {
        Some(plan) => plan.matrices(rect),
        None => {
            let (eye, _, view_projection) = matrices(
                &session.camera,
                ground,
                rect.width() / rect.height().max(1.0),
            );
            (eye, view_projection)
        }
    };
    // A mission map's Tech view (U) stands in for the map while it shows.
    let tech = session.mission.as_ref().is_some_and(|m| m.step.is_some());
    if !tech && session.blocks.view == View::Tech {
        session.blocks.view = session.blocks.mode_view();
    }
    if !panes.plan_mode && session.blocks.view != View::Tech {
        navigate(
            &input,
            &response,
            rect,
            &mut session.camera,
            map_size,
            !nudging,
        );
    }
    view_keys(ui, session, &input, layout_mode, tech);
    if session.blocks.view == View::Tech
        && let Some(link) = session.mission.clone()
    {
        out.size = None;
        let tech = crate::campaign::tech::show(ui, full, session, &link, content);
        out.edits.extend(tech.edits);
        strip::view_bar(ui.ctx(), session, full);
        return out;
    }
    // The keys act over the map, never while a text field takes typing (a search, a name).
    let typing = ui.ctx().egui_wants_keyboard_input();
    let mut pass = Pass::default();
    if response.hovered() && !input.modifiers.command && !typing {
        tool_keys(session, &input, &mut pass);
    }
    // Details and scenery lie on the dressed world, which their mode (Detail) shows.
    session.blocks.tools.detail.entered =
        matches!(session.blocks.tool, BlockTool::Detail | BlockTool::Scatter);
    session.blocks.tools.patch.entered = session.blocks.tool == BlockTool::Patch;
    let dressed = matches!(session.blocks.view, View::Generated | View::Split);
    let Some(blocks) = blocks_of(session) else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "This map has no blocks: its package is broken",
            egui::FontId::proportional(13.0),
            MUTED,
        );
        return out;
    };
    let pointer = response.hover_pos().or(response.interact_pointer_pos());
    let spec = session.blocks.tool.spec();
    let radius = spec.size.value(&mut session.blocks);
    let state = &session.blocks;
    let mut f = Frame {
        painter,
        view_projection,
        eye,
        rect,
        plan,
        layout_mode,
        blocks: &blocks,
        column: None,
        other: None,
        ray: pointer.map(|p| match plan {
            Some(plan) => plan.ray(rect, p),
            None => picking::Ray::through(view_projection, eye, rect, p),
        }),
        pointer,
        shift: input.modifiers.shift,
        input: &input,
        response: &response,
        content,
        docs,
        terrain: terrain.as_deref(),
        dressed,
        strokes: state.tool.strokes(state.brush || state.lasso),
        radius,
        symmetry: state.symmetry,
        map_size,
        typing,
    };
    // Picking: the ground under the pointer, nudged a little back towards the camera so a
    // block's top is chosen rather than the foot of the cliff below it.
    let hit = pointer.and_then(|p| match plan {
        Some(_) => f.pick_at(session, p),
        None => pick(session, view_projection, eye, rect, p).map(|p| {
            let back = (eye - p).normalize_or_zero();
            p + back * 0.15
        }),
    });
    f.column = hit.map(|p| (blocks.column_at(p.x, p.z), p));
    // Layout's split view shows the selection in its other pane too, seen as that pane
    // sees it.
    f.other = panes.split.filter(|_| layout_mode).map(|(left, right)| {
        if panes.plan_mode {
            let focus = session.camera.focus;
            let ground = session
                .map
                .as_ref()
                .map_or(0.0, |m| crate::map::tools::ground_at(m, focus[0], focus[1]));
            let aspect = right.width() / right.height().max(1.0);
            (right, matrices(&session.camera, ground, aspect).2)
        } else {
            (left, session.blocks.layout.plan.matrices(left).1)
        }
    });
    session.blocks.caches.last_view = Some((view_projection, rect));

    let hooks = spec.hooks;
    let mut area = blocks_tool::area(&session.blocks, radius);
    session.blocks.tools.ramp_note = None;
    (
        session.blocks.selection.hovered,
        session.blocks.selection.hovered_count,
    ) = (None, 0);
    match (session.blocks.drag.clone(), f.column) {
        (Some(mut drag), Some((c, p))) => {
            drag.to = c;
            // A grabbed selection follows the pointer over its level plane.
            let at = drag
                .grab
                .and_then(|y| f.ray.as_ref()?.on_plane(y))
                .map_or(glam::Vec2::new(p.x, p.z), |q| glam::Vec2::new(q.x, q.z));
            let last = drag.path.last().copied().unwrap_or(at.to_array());
            if glam::Vec2::from_array(last).distance(at) > 0.75 {
                drag.path.push(at.to_array());
            }
            area.from = drag.from;
            area.to = drag.to;
            area.path = drag.path.clone();
            hooks.drag(session, &f, &mut pass, &area, &drag, p);
            session.blocks.drag = Some(drag);
        }
        (None, Some((c, p))) => {
            area.from = c;
            area.to = c;
            area.path = vec![[p.x, p.z]];
            hooks.hover(session, &f, &mut pass, &area, c, p);
        }
        _ => {}
    }
    hooks.pointed(session, &f, &mut pass);
    mirrored_preview(session, &f, &pass);
    // What the hovered brush would lay, before a click.
    let hovered = f
        .column
        .map(|(_, p)| p)
        .filter(|_| session.blocks.drag.is_none() && plan.is_none());
    session.overlay.ghosts = brush_preview::hover(
        session,
        content,
        &blocks,
        &f.painter,
        &|q| project(view_projection, rect, q),
        hovered,
        f.shift,
    );
    strokes(session, &f, &mut pass, area);
    if spec.clicks == Clicks::Own {
        hooks.clicks(session, &f, &mut pass);
    }
    place_twin(session, content, docs, &mut pass, out.edits.is_empty());
    lock_menu(session, &f, &mut pass);
    if let Some((c, p)) = f.column
        && let Some(b) = blocks.get(c.0, c.1)
    {
        let mut text = format!("level {}  ·  {}", b.level, b.kind.name());
        if b.kind == BlockKind::Ramp && b.ramp > 0 {
            text += &format!("  ·  falls {}", ramp::falls(b.ramp));
        }
        if let Some(i) = blocks.ramp_under(p.x, p.z) {
            text += &format!("  ·  ramp falls {}", blocks.ramps[i].fall.name());
        }
        f.painter.text(
            rect.left_top() + egui::vec2(12.0, 12.0),
            egui::Align2::LEFT_TOP,
            text,
            egui::FontId::proportional(12.0),
            TEXT,
        );
    }
    hooks.overlay(session, &f, &mut pass);
    // The mission's cameras, with their frustums.
    if let Some(map) = session.map.as_ref() {
        cameras::draw(
            &f.painter,
            view_projection,
            rect,
            map,
            &session.blocks.selection.items,
        );
    }
    // The light layer: every placed light with its reach, the budget.
    let dragging = (session.blocks.tool == BlockTool::Lights
        && response.dragged_by(egui::PointerButton::Primary))
    .then(|| {
        Some(Rect::from_two_pos(
            input.pointer.press_origin()?,
            response.hover_pos()?,
        ))
    })
    .flatten();
    lights::draw(
        ui,
        session,
        content,
        &f.painter,
        view_projection,
        rect,
        f.column.map(|(_, p)| p),
        dragging,
    );
    playable_area(session, &f);
    // In the split view the overlays drawn since the scene (the hover, the drag, the
    // selection, the playable outline) are drawn again in the other pane, which shows
    // the same camera at the same size.
    if let (Some(start), Some((left, right))) = (mirror_from, panes.split) {
        let other = if session.blocks.right_pane {
            left
        } else {
            right
        };
        let delta = other.min - rect.min;
        let layer = ui.layer_id();
        ui.ctx().graphics_mut(|g| {
            let list = g.entry(layer);
            let copies: Vec<egui::Shape> = list
                .all_entries()
                .skip(start)
                .map(|c| {
                    let mut shape = c.shape.clone();
                    shape.translate(delta);
                    shape
                })
                .collect();
            list.extend(other, copies);
        });
    }
    let Pass {
        mut edits,
        live,
        turn,
        shown_turn,
        stroke,
        ..
    } = pass;
    if shown_turn.is_some() {
        session.tools.shown = shown_turn;
    }
    if let Some(by) = turn
        && let Some(edit) = turn_selection(session, content, docs, by, input.time)
    {
        edits.push(edit);
    }
    out.edits.extend(edits);
    // The toolbar at the left of the view, the view switch at its top (D142).
    let root = session.root.clone();
    toolbar::show(ui.ctx(), &mut session.blocks, &root, full);
    strip::view_bar(ui.ctx(), session, full);
    if let Some(docs) = docs {
        out.edits.extend(script::window(ui.ctx(), session, docs));
    }
    // The Ground textures window (D172): over the generated world, which it changes.
    if std::mem::take(&mut session.blocks.requests.open_ground) {
        textures.lab.open = true;
        toolbar::enter_mode(&mut session.blocks, toolbar::Mode::Detail);
    }
    // The mode picked by the bars or keys shows its own view.
    toolbar::reconcile(&mut session.blocks);
    if session.blocks.settle_view() {
        session.stale = true;
    }
    if let Some(biome) = session.map.as_ref().and_then(|m| m.biome.clone()) {
        out.edits.extend(crate::ground::window::window(
            ui.ctx(),
            session,
            crate::ground::window::Input {
                lab: textures.lab,
                biome: &biome,
                document: textures.document,
                content,
            },
        ));
    }
    // Something selected while Map or Debug shows: Select's panel shows it.
    if session.blocks.selection.items != held
        && !session.blocks.selection.items.is_empty()
        && matches!(
            session.blocks.category,
            toolbar::Category::Map | toolbar::Category::Debug
        )
    {
        session.blocks.category = toolbar::Category::Select;
    }
    if !layout_mode {
        minimap::show(ui.ctx(), session, full, rect, view_projection, eye);
    }
    // A mode that showed another view places the scene again.
    if std::mem::take(&mut session.blocks.requests.restage) {
        session.stale = true;
    }
    if let Some(op) = live
        && session.blocks.drag.is_some()
    {
        live_preview(session, &op);
    }
    if let Some((path, pointer, erase)) = stroke
        && session.blocks.drag.is_some()
    {
        detail::show(session, &path, pointer, erase);
    }
    out
}

/// The map's one panel: the chosen tool's settings, what is selected, the map's own
/// settings or the debug views (D142).
fn panel(
    ui: &mut Ui,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&crate::map::view::Docs>,
    package: Option<&std::path::Path>,
    out: &mut Out,
) {
    if !Panels::get(ui.ctx()).properties {
        return;
    }
    let mut edits = Vec::new();
    egui::Panel::right(egui::Id::new(("map-panel", &session.root)))
        .exact_size(312.0)
        .resizable(false)
        .show_separator_line(true)
        .frame(
            egui::Frame::new()
                .fill(PANEL)
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ui, |ui| {
            if let Some(error) = &session.error {
                ui.label(
                    RichText::new(error)
                        .size(11.0)
                        .color(Color32::from_rgb(240, 120, 110)),
                );
            }
            let _span = tracing::info_span!("map_panel").entered();
            edits = settings::show(ui, session, content, docs, package);
        });
    out.edits.extend(edits);
}

/// The panes: the split view puts the blocks (Layout's sheet) on the left and the
/// generated world on the right; the pane under the pointer is the one worked in (kept
/// through a drag). With a reference picture shown, each pane takes the picture's shape,
/// so the picture covers exactly what is rendered; Layout draws without one.
fn panes(session: &mut Session, response: &egui::Response, full: Rect) -> Panes {
    let layout_mode = session.blocks.mode == toolbar::Mode::Layout;
    let aspect = if layout_mode {
        None
    } else {
        session.blocks.reference.aspect()
    };
    let letterbox = |r: Rect| reference::letterbox(r, aspect);
    let split = (session.blocks.view == View::Split).then(|| {
        let middle = full.center().x;
        (
            letterbox(Rect::from_min_max(full.min, pos2(middle - 1.0, full.max.y))),
            letterbox(Rect::from_min_max(pos2(middle + 1.0, full.min.y), full.max)),
        )
    });
    if let Some((_, right)) = split
        && session.blocks.drag.is_none()
        && !response.dragged()
        && let Some(p) = response.hover_pos()
    {
        session.blocks.right_pane = right.contains(p);
    }
    let rect = match split {
        Some((_, right)) if session.blocks.right_pane => right,
        Some((left, _)) => left,
        None => letterbox(full),
    };
    Panes {
        full,
        rect,
        split,
        plan_mode: layout_mode && !(split.is_some() && session.blocks.right_pane),
        sheet: split.map_or(rect, |(left, _)| left),
    }
}

/// The scene's pictures in their panes, and the sizes they are wanted at. In the split
/// view (not Layout's, whose panes are seen differently) where the overlays begin among
/// the shapes drawn, to draw them again in the other pane.
fn draw_scene(
    ui: &Ui,
    session: &mut Session,
    panes: &Panes,
    texture: Option<egui::TextureId>,
    texture_generated: Option<egui::TextureId>,
    out: &mut Out,
) -> Option<usize> {
    let layout_mode = session.blocks.mode == toolbar::Mode::Layout;
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let scale = ui.ctx().pixels_per_point();
    let pixels = |r: Rect| [(r.width() * scale) as u32, (r.height() * scale) as u32];
    let full = panes.full;
    match panes.split {
        Some((left, right)) => {
            let full_painter = ui.painter_at(full);
            if let Some(texture) = texture
                && !layout_mode
            {
                full_painter.image(texture, left, uv, Color32::WHITE);
            }
            if let Some(texture) = texture_generated {
                full_painter.image(texture, right, uv, Color32::WHITE);
            }
            full_painter.vline(full.center().x, full.y_range(), Line::new(2.0, BORDER));
            // The world follows the blocks a moment after the last edit: a spinner while
            // it waits.
            if session.generated_due.is_some() {
                let at = Rect::from_center_size(
                    right.right_bottom() + egui::vec2(-20.0, -20.0),
                    egui::vec2(14.0, 14.0),
                );
                egui::Spinner::new().size(14.0).color(SOFT).paint_at(ui, at);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            if !layout_mode {
                out.size = Some(pixels(left));
            }
            out.size_generated = Some(pixels(right));
            (!layout_mode).then(|| {
                ui.ctx()
                    .graphics(|g| g.get(ui.layer_id()).map_or(0, |l| l.next_idx().0))
            })
        }
        None if layout_mode => None,
        None => {
            if let Some(texture) = texture {
                ui.painter_at(panes.rect)
                    .image(texture, panes.rect, uv, Color32::WHITE);
            }
            out.size = Some(pixels(panes.rect));
            session.blocks.reference.pixels = pixels(panes.rect);
            None
        }
    }
}

/// The view's own keys, wherever the pointer is, unless a field is being typed in: V keeps
/// the detailed world beside Layout's and Terrain's own, X the placing's precision, I the
/// reference picture, M the minimap, H where ground units walk, U a mission's tech.
fn view_keys(
    ui: &Ui,
    session: &mut Session,
    input: &egui::InputState,
    layout_mode: bool,
    tech: bool,
) {
    if input.modifiers.command || ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    if input.key_pressed(egui::Key::V) && session.blocks.mode != toolbar::Mode::Detail {
        let on = !session.blocks.keep_detail;
        if session.blocks.set_keep_detail(on) {
            session.stale = true;
        }
        // The sheet fits its new pane.
        session.blocks.layout.fit |= layout_mode;
    }
    let next = if input.key_pressed(egui::Key::X) {
        session.blocks.tools.free = !session.blocks.tools.free;
        None
    } else if layout_mode {
        None
    } else if input.key_pressed(reference::KEY) {
        session.blocks.reference.toggle(&session.root);
        // With no picture yet, Debug's panel asks for one.
        if std::mem::take(&mut session.blocks.reference.open) {
            toolbar::enter(&mut session.blocks, toolbar::Category::Debug);
        }
        None
    } else if input.key_pressed(egui::Key::M) {
        let mut panels = Panels::get(ui.ctx());
        panels.minimap = !panels.minimap;
        panels.set(ui.ctx());
        None
    } else if let Some(mode) = [(egui::Key::H, View::Pathing), (egui::Key::U, View::Tech)]
        .into_iter()
        .filter(|(_, mode)| tech || *mode != View::Tech)
        .find_map(|(key, mode)| input.key_pressed(key).then_some(mode))
    {
        Some(session.blocks.toggle(mode))
    } else {
        None
    };
    if let Some(next) = next
        && session.blocks.set_view(next)
    {
        session.stale = true;
    }
}

/// The tools' keys over the map: each tool's own (the table's), the current tool's (Q
/// and E), B the area's shape, Y the mirror, `[` `]` the brush's size, 1–9 the mode's
/// toolbar (D142) and F1–F3 the modes.
fn tool_keys(session: &mut Session, input: &egui::InputState, pass: &mut Pass) {
    // The key's own modifiers: held Shift as the key went down.
    let shifted = |key: egui::Key| {
        input.modifiers.shift
            || input.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. }
                    if *k == key && modifiers.shift)
            })
    };
    let mut keys: Vec<egui::Key> = TOOLS.iter().map(|t| t.key.key).collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        if !input.key_pressed(key) {
            continue;
        }
        match bound(key, shifted(key)) {
            Some(Ok(spec)) => choose(&mut session.blocks, spec),
            Some(Err(Extra::LightLayer)) => {
                session.blocks.lights.shown = !session.blocks.lights.shown;
            }
            Some(Err(Extra::Measure)) => {
                toolbar::enter(&mut session.blocks, toolbar::Category::Measure);
            }
            None => {}
        }
    }
    session.blocks.tool.spec().hooks.keys(session, input, pass);
    let state = &mut session.blocks;
    if input.key_pressed(egui::Key::B) {
        // Box, brush, lasso.
        (state.brush, state.lasso) = match (state.brush, state.lasso) {
            (false, false) => (true, false),
            (true, false) => (false, true),
            _ => (false, false),
        };
    }
    if input.key_pressed(egui::Key::Y) {
        let all = Symmetry::ALL;
        let i = all.iter().position(|s| *s == state.symmetry).unwrap_or(0);
        state.symmetry = all[(i + 1) % all.len()];
    }
    let grow = i32::from(input.key_pressed(egui::Key::CloseBracket))
        - i32::from(input.key_pressed(egui::Key::OpenBracket));
    if grow != 0 {
        let spec = state.tool.spec();
        if !spec.hooks.grow(state, grow) {
            spec.size.grow(state, grow);
        }
    }
    let categories = state.mode.categories();
    for (key, category) in toolbar::NUMBERS.iter().zip(categories) {
        if input.key_pressed(*key) && !input.modifiers.shift {
            toolbar::enter(state, *category);
        }
    }
    for mode in toolbar::Mode::ALL {
        if input.key_pressed(mode.key()) {
            toolbar::enter_mode(state, mode);
        }
    }
    toolbar::reconcile(state);
}

/// The mirror's twin of what the pointer would change.
fn mirrored_preview(session: &Session, f: &Frame, pass: &Pass) {
    let (Some(o), Some(map)) = (&pass.shown, session.map.as_ref()) else {
        return;
    };
    if f.symmetry == Symmetry::None {
        return;
    }
    let twin = f.symmetry.op(o, f.map_size, f.blocks.side as i32);
    let faint = Color32::from_rgba_unmultiplied(255, 214, 120, 110);
    if twin.tool().cellwise() {
        for q in &twin.area.path {
            let y = crate::map::tools::ground_at(map, q[0], q[1]);
            f.ring(map, Vec3::new(q[0], y, q[1]), f.radius.max(0.5), faint);
        }
    } else if f.strokes {
        f.preview(map, &twin, faint);
    } else {
        f.outline(twin.area.from, twin.area.to, faint);
    }
}

/// The pointer's presses: a drag begins where the button went down (unless the tool
/// stamps or takes its own clicks), and a drag or click that ends is finished by the tool.
fn strokes(session: &mut Session, f: &Frame, pass: &mut Pass, mut area: Area) {
    let spec = session.blocks.tool.spec();
    let response = f.response;
    let stamping = spec.clicks == Clicks::Stamp;
    let dragging = spec.clicks == Clicks::Drag;
    if response.drag_started_by(egui::PointerButton::Primary)
        && dragging
        && !session.blocks.requests.dismissing
        && let Some((c, p)) = f.column
    {
        // A drag begins where the button went down, not where it has moved to by the
        // time it counts as a drag: what was pressed on is what moves.
        let origin = f.input.pointer.press_origin();
        let (c, p) = origin
            .and_then(|o| f.pick_at(session, o))
            .map_or((c, p), |o| (f.blocks.column_at(o.x, o.z), o));
        let grab = spec.hooks.begin(session, f, origin, p);
        let start = grab
            .zip(origin)
            .and_then(|(y, o)| f.ray_at(o).on_plane(y))
            .map_or([p.x, p.z], |q| [q.x, q.z]);
        session.blocks.drag = Some(Drag {
            from: c,
            to: c,
            path: vec![start],
            grab,
        });
    }
    let mut finished = None;
    if response.drag_stopped_by(egui::PointerButton::Primary) && dragging {
        finished = session.blocks.drag.take();
    } else if (response.clicked_by(egui::PointerButton::Primary)
        || (stamping && response.drag_stopped_by(egui::PointerButton::Primary)))
        && spec.clicks != Clicks::Own
        && !session.blocks.requests.dismissing
        && let Some((c, p)) = f.column
    {
        finished = Some(Drag {
            from: c,
            to: c,
            path: vec![[p.x, p.z]],
            grab: None,
        });
    }
    if session.blocks.drag.is_none() && finished.is_none() {
        restore(session);
        detail::abandon(session);
        session.blocks.tools.scatter.preview = None;
    }
    if let Some(drag) = finished {
        session.blocks.caches.shown = restore_keeping(session);
        area.from = drag.from;
        area.to = drag.to;
        area.path = drag.path;
        spec.hooks
            .finish(session, f, pass, area, drag.grab.is_some());
        session.blocks.caches.shown = None;
    }
}

/// A placement's twin, once the map has taken the first (and nothing else changed it
/// this frame: `quiet`).
fn place_twin(
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&crate::map::view::Docs>,
    pass: &mut Pass,
    quiet: bool,
) {
    let Some(twin) = session.blocks.requests.twin.clone() else {
        return;
    };
    let (Some(content), Some(docs)) = (content, docs) else {
        return;
    };
    if session.loaded_at == twin.after || !quiet || !pass.edits.is_empty() {
        return;
    }
    session.blocks.requests.twin = None;
    let land = landing(content, &twin.placing, twin.at, session.blocks.tools.free);
    let terrain = sim_terrain(session, content);
    let fits = match (session.map.as_ref(), terrain.as_deref()) {
        (Some(map), Some(t)) => problem(map, content, t, &twin.placing, &land, &[]).is_none(),
        _ => true,
    };
    if fits {
        pass.edits.extend(place(
            session,
            content,
            docs,
            &twin.placing,
            twin.owner,
            twin.at,
        ));
    }
}

/// A right click (without moving: a right drag pans) on something opens its menu: Lock
/// or Unlock (D175). It finds locked things too.
fn lock_menu(session: &mut Session, f: &Frame, pass: &mut Pass) {
    let response = f.response;
    if response.secondary_clicked() && session.blocks.drag.is_none() {
        let at = f.input.pointer.interact_pos().or(f.pointer);
        session.blocks.selection.context = at.and_then(|o| {
            let ray = f.ray_at(o);
            picking::under_any(session, &ray, f.pick_at(session, o))
        });
    }
    let Some((kind, id)) = session.blocks.selection.context.clone() else {
        return;
    };
    let locked = session
        .map
        .as_ref()
        .is_some_and(|m| lock::is_locked(m, kind, &id));
    let mut chosen = None;
    let shown = response.context_menu(|ui| {
        let text = if locked { "Unlock" } else { "Lock" };
        let item = ui.add_enabled(lock::lockable(kind), egui::Button::new(text));
        let item = item.on_disabled_hover_text("Starts and cameras don't lock");
        if item.clicked() {
            chosen = Some(!locked);
            ui.close();
        }
    });
    if let (Some(lock_it), Some(docs)) = (chosen, f.docs) {
        pass.edits
            .extend(lock::set(session, docs, kind, &id, lock_it));
        // A locked thing leaves the selection: nothing moves it by accident.
        if lock_it {
            session
                .blocks
                .selection
                .items
                .retain(|s| *s != (kind, id.clone()));
        }
    }
    if shown.is_none() || chosen.is_some() {
        session.blocks.selection.context = None;
    }
}

/// The playable area: a strong line round it, on the ground, and its size at a corner.
fn playable_area(session: &Session, f: &Frame) {
    let Some(map) = session.map.as_ref() else {
        return;
    };
    let rect = f.rect;
    let area = map.playable_area();
    let (x0, z0) = (area.x as f32, area.z as f32);
    let (x1, z1) = ((area.x + area.width) as f32, (area.z + area.height) as f32);
    let corners = [(x0, z0), (x1, z0), (x1, z1), (x0, z1), (x0, z0)];
    let mut line = Vec::new();
    let mut lines = Vec::new();
    for pair in corners.windows(2) {
        let ((ax, az), (bx, bz)) = (pair[0], pair[1]);
        let steps = ((bx - ax).abs() + (bz - az).abs()).max(1.0) as usize;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            let (x, z) = (ax + (bx - ax) * t, az + (bz - az) * t);
            let y = crate::map::tools::ground_at(map, x, z) + 0.25;
            match f.project(Vec3::new(x, y, z)) {
                Some(p) if rect.expand(200.0).contains(p) => line.push(p),
                _ => {
                    if line.len() > 1 {
                        lines.push(std::mem::take(&mut line));
                    }
                    line.clear();
                }
            }
        }
    }
    if line.len() > 1 {
        lines.push(line);
    }
    for l in lines {
        f.painter.add(egui::Shape::line(
            l.clone(),
            Line::new(5.0, Color32::from_black_alpha(150)),
        ));
        f.painter.add(egui::Shape::line(
            l,
            Line::new(2.5, Color32::from_rgb(255, 214, 120)),
        ));
    }
    if let Some(p) = f.project(Vec3::new(
        x0,
        crate::map::tools::ground_at(map, x0, z0) + 0.25,
        z0,
    )) && rect.contains(p)
    {
        f.painter.text(
            p + egui::vec2(6.0, -6.0),
            egui::Align2::LEFT_BOTTOM,
            format!("playable {} × {}", area.width, area.height),
            egui::FontId::proportional(11.0),
            Color32::from_rgb(255, 214, 120),
        );
    }
}
