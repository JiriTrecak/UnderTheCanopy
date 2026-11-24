//! The block editor's view: the map pane (or Layout's sheet, or both split), the camera,
//! the keys, each tool's hover, drag and click, and the overlays.

use super::*;
use super::{apply, place};
use crate::map::Session;
use crate::map::tools::Picked;
use crate::map::view::{Out, matrices, navigate, pick, project, step};
use crate::theme::*;
use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::BlockKind;
use egui::{Color32, Rect, RichText, Sense, Stroke as Line, Ui, pos2};
use glam::{Vec2, Vec3};

/// What the Ground textures window (D171) needs: the editor's lab, and the map's biome
/// document as the store holds it.
pub struct Ground<'a> {
    pub lab: &'a mut crate::ground::Lab,
    pub document: Option<&'a serde_json::Value>,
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
    let held = session.blocks.selection.clone();
    // A click that closes an open picker does nothing else on the map.
    if ui.input(|i| i.pointer.any_pressed()) {
        session.blocks.dismissing = egui::Popup::is_any_open(ui.ctx());
    }
    // The toolbar's category follows the tool, however it was picked; the view follows
    // the mode.
    toolbar::reconcile(&mut session.blocks);
    if session.blocks.settle_view() {
        session.stale = true;
    }
    // The map's one panel: the chosen tool's settings, what is selected, the map's own
    // settings or the debug views (D142).
    if Panels::get(ui.ctx()).properties {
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
    out.preview = std::mem::take(&mut session.blocks.write_picture);
    // Place and Select check what they put down as the game would.
    session.overlay = Default::default();
    let terrain = match (content, session.blocks.tool) {
        (Some(content), BlockTool::Place | BlockTool::Select) => {
            let _span = tracing::info_span!("map_sim_terrain").entered();
            sim_terrain(session, content)
        }
        _ => None,
    };
    let full = ui.available_rect_before_wrap();
    let mut response = ui.allocate_rect(full, Sense::click_and_drag());
    ui.painter_at(full).rect_filled(full, 0, RAISED);
    session.blocks.reference.restore(&session.root);
    // Layout (D191) draws the map from above itself: no scene and no reference; split, its
    // sheet on the left and the generated world on the right.
    let layout_mode = session.blocks.mode == toolbar::Mode::Layout;
    // With a reference picture shown, the view takes the picture's shape (each pane of
    // the split view does), so the picture covers exactly what is rendered.
    let aspect = if layout_mode {
        None
    } else {
        session.blocks.reference.aspect()
    };
    let letterbox = |r: Rect| reference::letterbox(r, aspect);
    // The split view: the blocks (Layout's sheet) on the left, the generated world on the
    // right; the pane under the pointer is the one worked in (kept through a drag).
    let split = session.blocks.view == View::Split;
    let panes = split.then(|| {
        let middle = full.center().x;
        (
            letterbox(Rect::from_min_max(full.min, pos2(middle - 1.0, full.max.y))),
            letterbox(Rect::from_min_max(pos2(middle + 1.0, full.min.y), full.max)),
        )
    });
    if let Some((_, right)) = panes
        && session.blocks.drag.is_none()
        && !response.dragged()
        && let Some(p) = response.hover_pos()
    {
        session.blocks.right_pane = right.contains(p);
    }
    let rect = match panes {
        Some((left, right)) => {
            if session.blocks.right_pane {
                right
            } else {
                left
            }
        }
        None => letterbox(full),
    };
    // The pane worked in shows Layout's sheet: the tools work through its projection.
    let plan_mode = layout_mode && !(split && session.blocks.right_pane);
    let sheet = panes.map_or(rect, |(left, _)| left);
    let painter = ui.painter_at(rect);
    let Some(map) = session.map.as_ref() else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Loading the map…",
            egui::FontId::proportional(12.0),
            FAINT,
        );
        return out;
    };
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    // In the split view, where the overlays (the hover, the drag, the selection, the
    // playable outline) begin among the shapes drawn: they are drawn again in the other
    // pane, which shows the same camera at the same size.
    let mut mirror_from = None;
    let scale = ui.ctx().pixels_per_point();
    let pixels = |r: Rect| [(r.width() * scale) as u32, (r.height() * scale) as u32];
    match panes {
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
            // Layout's two panes are seen differently: the selection is drawn in each
            // (below) instead.
            mirror_from = (!layout_mode).then(|| {
                ui.ctx()
                    .graphics(|g| g.get(ui.layer_id()).map_or(0, |l| l.next_idx().0))
            });
        }
        None if layout_mode => {}
        None => {
            if let Some(texture) = texture {
                painter.image(texture, rect, uv, Color32::WHITE);
            }
            out.size = Some(pixels(rect));
            session.blocks.reference.pixels = pixels(rect);
        }
    }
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
    let nudging = session.blocks.tool == BlockTool::Select && !session.blocks.selection.is_empty();
    // Layout's map sheet, under everything the tools draw; Space and a left drag pan it,
    // and the tools leave that drag alone.
    if layout_mode {
        let panning = layout::navigate(
            &input,
            &response,
            sheet,
            &mut session.blocks.layout,
            map_size,
            !nudging,
            plan_mode,
        );
        if panning {
            use egui::response::Flags;
            response.flags.remove(
                Flags::CLICKED | Flags::DRAG_STARTED | Flags::DRAGGED | Flags::DRAG_STOPPED,
            );
        }
        layout::draw(ui.ctx(), &ui.painter_at(sheet), session, content, sheet);
    }
    let Some(map) = session.map.as_ref() else {
        return out;
    };
    let ground =
        crate::map::tools::ground_at(map, session.camera.focus[0], session.camera.focus[1]);
    let plan = plan_mode.then_some(session.blocks.layout.plan);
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
    // The ground and the pointer's ray under a screen point: down through the plan in
    // Layout, from the eye in 3D.
    let pick_at = move |session: &Session, o: egui::Pos2| match plan {
        Some(plan) => session.map.as_ref().map(|m| plan.ground(m, rect, o)),
        None => pick(session, view_projection, eye, rect, o),
    };
    let ray_at = move |o: egui::Pos2| match plan {
        Some(plan) => plan.ray(rect, o),
        None => picking::Ray::through(view_projection, eye, rect, o),
    };
    // A mission map's Tech view (U) stands in for the map while it shows.
    let tech = session.mission.as_ref().is_some_and(|m| m.step.is_some());
    if !tech && session.blocks.view == View::Tech {
        session.blocks.view = session.blocks.mode_view();
    }
    if !plan_mode && session.blocks.view != View::Tech {
        navigate(
            &input,
            &response,
            rect,
            &mut session.camera,
            map_size,
            !nudging,
        );
    }
    // V keeps the detailed world beside Layout's and Terrain's own, H shows where ground
    // units walk and back, M shows or hides the minimap, wherever the pointer is, unless a
    // field is being typed in.
    if !input.modifiers.command && !ui.ctx().egui_wants_keyboard_input() {
        if input.key_pressed(egui::Key::V) && session.blocks.mode != toolbar::Mode::Detail {
            let on = !session.blocks.keep_detail;
            if session.blocks.set_keep_detail(on) {
                session.stale = true;
            }
            // The sheet fits its new pane.
            session.blocks.layout.fit |= layout_mode;
        }
        let next = if layout_mode {
            // Layout: X the placing's precision.
            if input.key_pressed(egui::Key::X) {
                session.blocks.free = !session.blocks.free;
            }
            None
        } else if input.key_pressed(egui::Key::X) {
            session.blocks.free = !session.blocks.free;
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
    // Q or E pressed: how far to turn what Select holds (done once the view is drawn).
    let mut turn = None;
    if response.hovered() && !input.modifiers.command && !typing {
        for tool in BlockTool::ALL {
            // Paint shares C with Cells (Shift C), Patch U with Scatter (Shift U), Outline
            // O with Round (Shift O), River W with Level (Shift W), Hill K with Shape
            // (Shift K).
            if !matches!(
                tool,
                BlockTool::Paint
                    | BlockTool::Patch
                    | BlockTool::Outline
                    | BlockTool::River
                    | BlockTool::Hill
            ) && input.key_pressed(tool.key())
            {
                // The key's own modifiers: held Shift as the key went down.
                let shifted = input.modifiers.shift
                    || input.events.iter().any(|e| {
                        matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. }
                            if *key == tool.key() && modifiers.shift)
                    });
                if tool == BlockTool::Cells {
                    // C: Kinds cell by cell, Shift C by whole blocks.
                    session.blocks.memory.kinds_cells = !shifted;
                    toolbar::enter_sub(&mut session.blocks, toolbar::Sub::Kinds);
                } else if tool == BlockTool::Lights && shifted {
                    // Shift L: the light layer with every tool.
                    session.blocks.lights.shown = !session.blocks.lights.shown;
                } else if tool == BlockTool::Ramp && session.blocks.tool == BlockTool::Ramp {
                    // R again: straight or natural edges.
                    use canopy_content::map::ramp::Edges;
                    let state = &mut session.blocks;
                    state.ramp.edges = match state.ramp.edges {
                        Edges::Straight => Edges::Natural,
                        Edges::Natural => Edges::Straight,
                    };
                } else if tool == BlockTool::Scatter && shifted {
                    toolbar::enter_sub(&mut session.blocks, toolbar::Sub::Patch);
                } else if tool == BlockTool::Round && shifted {
                    toolbar::enter_sub(&mut session.blocks, toolbar::Sub::Outlines);
                } else if tool == BlockTool::Level && shifted {
                    toolbar::enter_sub(&mut session.blocks, toolbar::Sub::Rivers);
                } else if tool == BlockTool::Shape && shifted {
                    toolbar::enter_sub(&mut session.blocks, toolbar::Sub::Hills);
                } else if tool == BlockTool::Select && shifted {
                    // Shift S: Layout's Measure.
                    toolbar::enter(&mut session.blocks, toolbar::Category::Measure);
                } else if tool == BlockTool::Place {
                    // P: Gameplay's placing.
                    toolbar::enter_sub(&mut session.blocks, toolbar::Sub::Gameplay);
                } else {
                    session.blocks.tool = tool;
                    if tool == BlockTool::Select {
                        session.blocks.category = toolbar::Category::Select;
                    }
                }
            }
        }
        // Q and E turn a base being placed by an eighth (D167).
        if session.blocks.tool == BlockTool::Place
            && matches!(
                session.blocks.placing,
                Placing::MainBase(_) | Placing::Expansion
            )
        {
            for (key, sign) in [(egui::Key::Q, -1), (egui::Key::E, 1)] {
                if input.key_pressed(key) {
                    let now = session
                        .tools
                        .turn
                        .or(session.tools.shown)
                        .unwrap_or(canopy_content::map::bases::Turn::S);
                    session.tools.turn = Some(now.turned(sign));
                }
            }
        }
        // Q and E turn what Select holds, 15° a press (Shift: a quarter turn).
        if session.blocks.tool == BlockTool::Select && !session.blocks.selection.is_empty() {
            for (key, sign) in [(egui::Key::Q, -1.0), (egui::Key::E, 1.0)] {
                if input.key_pressed(key) {
                    let shifted = input.modifiers.shift
                        || input.events.iter().any(|e| {
                            matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. }
                                if *k == key && modifiers.shift)
                        });
                    turn = Some(sign * if shifted { 90.0 } else { 15.0 });
                }
            }
        }
        if input.key_pressed(egui::Key::B) {
            // Box, brush, lasso.
            let state = &mut session.blocks;
            (state.brush, state.lasso) = match (state.brush, state.lasso) {
                (false, false) => (true, false),
                (true, false) => (false, true),
                _ => (false, false),
            };
        }
        if input.key_pressed(egui::Key::Y) {
            let all = Symmetry::ALL;
            let i = all
                .iter()
                .position(|s| *s == session.blocks.symmetry)
                .unwrap_or(0);
            session.blocks.symmetry = all[(i + 1) % all.len()];
        }
        let grow = i32::from(input.key_pressed(egui::Key::CloseBracket))
            - i32::from(input.key_pressed(egui::Key::OpenBracket));
        if grow != 0 {
            let state = &mut session.blocks;
            if state.tool.cellwise() {
                state.cell_radius = (state.cell_radius as i32 + grow).clamp(1, 16) as u8;
            } else if state.tool == BlockTool::Ground {
                state.paint_radius = (state.paint_radius + grow as f32 * 0.5).clamp(0.5, 24.0);
            } else if state.tool == BlockTool::Shape {
                state.shape_radius = (state.shape_radius + grow as f32 * 2.0).clamp(2.0, 64.0);
            } else if state.tool == BlockTool::Detail {
                state.detail.radius =
                    (state.detail.radius + grow as f32 * 0.5).clamp(0.0, detail::WIDEST);
            } else if state.tool == BlockTool::Scatter {
                state.scatter.radius =
                    (state.scatter.radius + grow as f32).clamp(1.0, scatter::WIDEST);
            } else if state.tool == BlockTool::Patch {
                state.patch.radius = (state.patch.radius + grow as f32).clamp(1.0, patch::WIDEST);
            } else if state.tool == BlockTool::Ramp {
                use canopy_content::map::ramp::{LEAST, MOST};
                state.ramp.width =
                    (state.ramp.width as i32 + 2 * grow).clamp(LEAST as i32, MOST as i32) as u8;
            } else {
                state.radius = (state.radius as i32 + grow * 2).clamp(0, 32) as u8;
            }
        }
        // 1–9: the mode's toolbar, top to bottom (D142); F1–F3 the modes.
        let categories = session.blocks.mode.categories();
        for (key, category) in toolbar::NUMBERS.iter().zip(categories) {
            if input.key_pressed(*key) && !input.modifiers.shift {
                toolbar::enter(&mut session.blocks, *category);
            }
        }
        for mode in toolbar::Mode::ALL {
            if input.key_pressed(mode.key()) {
                toolbar::enter_mode(&mut session.blocks, mode);
            }
        }
        toolbar::reconcile(&mut session.blocks);
    }
    // Details and scenery lie on the dressed world, which their mode (Detail) shows.
    let brushing = matches!(session.blocks.tool, BlockTool::Detail | BlockTool::Scatter);
    let patching = session.blocks.tool == BlockTool::Patch;
    session.blocks.detail.entered = brushing;
    session.blocks.patch.entered = patching;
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
    // Picking: the ground under the pointer, nudged a little back towards the camera so a
    // block's top is chosen rather than the foot of the cliff below it.
    let hit = pointer.and_then(|p| match plan {
        Some(_) => pick_at(session, p),
        None => pick(session, view_projection, eye, rect, p).map(|p| {
            let back = (eye - p).normalize_or_zero();
            p + back * 0.15
        }),
    });
    let column = hit.map(|p| (blocks.column_at(p.x, p.z), p));
    let shift = input.modifiers.shift;
    // Select picks by the pointer's ray (`picking`): what is seen there, raised or not.
    let ray = pointer.map(ray_at);
    session.blocks.last_view = Some((view_projection, rect));
    // A model box's edges, projected.
    let wire = |b: &picking::Bounds, color: Color32| {
        let corners = b.corners().map(|c| project(view_projection, rect, c));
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
                painter.line_segment([a, b], Line::new(1.5, color));
            }
        }
    };

    // A box of blocks' top outline, projected.
    let outline = |(x, z): (i32, i32), (x2, z2): (i32, i32), color: Color32| {
        let halo = MAP_HALO as f32;
        let (x0, x1) = (x.min(x2), x.max(x2) + 1);
        let (z0, z1) = (z.min(z2), z.max(z2) + 1);
        let y = area((x, z), (x2, z2))
            .map(|(cx, cz)| mesh::top(blocks.at(cx, cz)))
            .fold(f32::MIN, f32::max)
            + 0.05;
        let corners = [(x0, z0), (x1, z0), (x1, z1), (x0, z1), (x0, z0)];
        let points: Vec<_> = corners
            .iter()
            .filter_map(|&(cx, cz)| {
                project(
                    view_projection,
                    rect,
                    Vec3::new(cx as f32 - halo, y, cz as f32 - halo),
                )
            })
            .collect();
        if points.len() == 5 {
            painter.add(egui::Shape::line(points, Line::new(2.0, color)));
        }
    };

    let state = &session.blocks;
    let strokes = state.tool.strokes(state.brush || state.lasso);
    let radius = match state.tool {
        BlockTool::Cells | BlockTool::Walls | BlockTool::Grass => state.cell_radius as f32,
        BlockTool::Ground => state.paint_radius,
        BlockTool::Shape => state.shape_radius,
        BlockTool::Detail => state.detail.radius,
        BlockTool::Scatter => state.scatter.radius,
        BlockTool::Patch => state.patch.radius,
        _ => state.radius as f32,
    };
    // A ring on the ground around `at`, `r` cells across.
    let ring = |at: Vec3, r: f32, color: Color32| {
        let points: Vec<_> = (0..=32)
            .filter_map(|k| {
                let a = k as f32 / 32.0 * std::f32::consts::TAU;
                let p = Vec2::new(at.x, at.z) + Vec2::from_angle(a) * r;
                let y = crate::map::tools::ground_at(map, p.x, p.y) + 0.1;
                project(view_projection, rect, Vec3::new(p.x, y, p.y))
            })
            .collect();
        if points.len() > 2 {
            painter.add(egui::Shape::line(points, Line::new(1.5, color)));
        }
    };
    // A footprint `w` × `h` cells round (`x`, `z`), on the ground.
    let ground_rect = |x: f32, z: f32, w: f32, h: f32, color: Color32| {
        let (hw, hh) = (w / 2.0, h / 2.0);
        let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh), (-hw, -hh)];
        let mut points = Vec::new();
        for pair in corners.windows(2) {
            for k in 0..8 {
                let t = k as f32 / 8.0;
                let px = x + pair[0].0 + (pair[1].0 - pair[0].0) * t;
                let pz = z + pair[0].1 + (pair[1].1 - pair[0].1) * t;
                let y = crate::map::tools::ground_at(map, px, pz) + 0.15;
                points.extend(project(view_projection, rect, Vec3::new(px, y, pz)));
            }
        }
        points.extend(points.first().copied());
        painter.add(egui::Shape::line(points, Line::new(2.0, color)));
    };
    let preview = |op: &BlockOp, color: Color32| {
        if matches!(op.tool, BlockTool::Shape | BlockTool::Ground) && !op.fill {
            // The brush on the surface, in gold: its reach, and where it starts to fade.
            let color = Color32::from_rgba_unmultiplied(255, 214, 120, color.a());
            if let Some(q) = op.path.last() {
                let at = Vec3::new(q[0], 0.0, q[1]);
                let reach = if op.tool == BlockTool::Ground {
                    op.radius.max(0.25)
                } else {
                    op.radius.max(1.0)
                };
                ring(at, reach, color);
                let falloff = op.sculpt.as_ref().map_or(0.0, |s| s.falloff);
                if falloff > 0.05 && falloff < 0.95 {
                    ring(at, reach * (1.0 - falloff), color.gamma_multiply(0.55));
                }
                let y = crate::map::tools::ground_at(map, q[0], q[1]);
                if let (Some(a), Some(b)) = (
                    project(view_projection, rect, Vec3::new(q[0], y, q[1])),
                    project(view_projection, rect, Vec3::new(q[0], y + 1.5, q[1])),
                ) {
                    painter.line_segment([a, b], Line::new(1.5, color));
                }
            }
            return;
        }
        if op.tool.cellwise() {
            return;
        }
        if op.tool == BlockTool::Slope && op.reverse {
            slope::highlight(
                &painter,
                &|q| project(view_projection, rect, q),
                &|x, z| crate::map::tools::ground_at(map, x, z),
                &blocks,
                op,
            );
            return;
        }
        // A box's outline; a brush's or lasso's blocks by the edges round them.
        if !op.tool.strokes(op.brush) || op.path.is_empty() {
            outline(op.from, op.to, color);
            return;
        }
        let cells: std::collections::BTreeSet<(i32, i32)> =
            footprint(&blocks, op).into_iter().collect();
        let halo = MAP_HALO as f32;
        for &(x, z) in &cells {
            let y = mesh::top(blocks.at(x, z)) + 0.05;
            let at = |cx: i32, cz: i32| {
                project(
                    view_projection,
                    rect,
                    Vec3::new(cx as f32 - halo, y, cz as f32 - halo),
                )
            };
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
                    painter.line_segment([p, q], Line::new(2.0, color));
                }
            }
        }
    };
    let symmetry = state.symmetry;
    let side = blocks.side as i32;
    let mut shown: Option<BlockOp> = None;
    let mut live: Option<BlockOp> = None;
    let mut op = BlockOp {
        tool: state.tool,
        reverse: shift,
        kind: if state.tool == BlockTool::Cells {
            state.cell_kind
        } else {
            state.kind
        },
        ground: match state.tool {
            BlockTool::Walls => state.wall,
            BlockTool::Grass => state.grass,
            _ => state.ground,
        },
        point: column.map(|(_, p)| [p.x, p.z]),
        brush: state.brush || state.lasso,
        fill: state.lasso
            && !matches!(
                state.tool,
                BlockTool::Ramp
                    | BlockTool::Cut
                    | BlockTool::Place
                    | BlockTool::Select
                    | BlockTool::Shape
            ),
        radius,
        slope: state.slope,
        sculpt: match state.tool {
            BlockTool::Shape => {
                let mut s = state.sculpt.clone();
                if shift && s.brush == sculpt::Brush::Raise {
                    s.brush = sculpt::Brush::Lower;
                }
                Some(s)
            }
            BlockTool::Ground => Some(sculpt::Sculpt {
                strength: state.paint_strength,
                falloff: state.paint_falloff,
                noise: state.paint_noise,
                ..sculpt::Sculpt::default()
            }),
            _ => None,
        },
        ..BlockOp::new(state.tool, (0, 0), (0, 0))
    };
    // Slope clears old hills: whatever hill the pointer is on, whole (no width, no lasso).
    if state.tool == BlockTool::Slope {
        op.reverse = true;
        op.radius = 0.0;
        op.fill = false;
    }
    let mut ghost = None;
    let mut shown_turn = None;
    let mut ramp_note: Option<String> = None;
    let mut ramp_hover = None;
    // What a click of Select would pick where the pointer is, and how many lie there.
    let mut hovered_pick: Option<(Option<(Picked, String)>, usize)> = None;
    let mut moved: Vec<(usize, Vec3)> = Vec::new();
    // The Patch tool's stroke under way, as it will be.
    let mut patch_shown: Option<patch::Shown> = None;
    // The Detail brush's stroke under way: its path, the pointer, whether it erases.
    let mut stroke: Option<(Vec<[f32; 2]>, [f32; 2], bool)> = None;
    match (&session.blocks.drag, column) {
        (Some(drag), Some((c, p))) => {
            let mut drag = drag.clone();
            drag.to = c;
            // A grabbed selection follows the pointer over its level plane.
            let at = drag
                .grab
                .and_then(|y| ray?.on_plane(y))
                .map_or(Vec2::new(p.x, p.z), |q| Vec2::new(q.x, q.z));
            let last = drag.path.last().copied().unwrap_or(at.to_array());
            if Vec2::from_array(last).distance(at) > 0.75 {
                drag.path.push(at.to_array());
            }
            op.from = drag.from;
            op.to = drag.to;
            op.path = drag.path.clone();
            if op.tool == BlockTool::Lights {
                // The light layer draws its own box.
            } else if op.tool == BlockTool::Detail {
                // The brush where it is; the map shows what it lays (`detail::show`).
                ring(p, radius.max(0.15), Color32::from_white_alpha(200));
                stroke = dressed.then(|| (op.path.clone(), [p.x, p.z], shift));
            } else if op.tool == BlockTool::Scatter {
                // The brush where it is, and where the stroke lays its pieces (or, with
                // Shift, the pieces it takes away): they become scenery when it ends.
                ring(p, radius, Color32::from_white_alpha(200));
                if let Some(content) = content {
                    let color = if shift {
                        Color32::from_rgb(240, 90, 80)
                    } else {
                        Color32::from_rgb(140, 220, 120)
                    };
                    let symmetry = session.blocks.symmetry;
                    let shown = scatter::preview(
                        map,
                        &mut session.blocks.scatter,
                        symmetry,
                        content,
                        &op.path,
                        shift,
                    );
                    for [x, z, r] in shown {
                        let y = crate::map::tools::ground_at(map, x, z);
                        ring(Vec3::new(x, y, z), r.max(0.3), color);
                    }
                }
            } else if op.tool == BlockTool::Patch {
                // The brush where it is (not while the patch moves), and the outline the
                // stroke makes with its pieces where they are quick to make.
                if !session.blocks.patch.moving {
                    ring(p, radius, Color32::from_white_alpha(200));
                }
                patch_shown = Some(patch::show(
                    map,
                    &mut session.blocks.patch,
                    content,
                    &op.path,
                    shift,
                ));
            } else if op.tool != BlockTool::Select {
                if strokes {
                    preview(&op, SOFT);
                } else {
                    outline(drag.from, c, SOFT);
                }
                shown = Some(op.clone());
            } else if let (Some(a), Some(content)) = (drag.path.first(), content)
                && drag.grab.is_some()
            {
                // The selection follows the pointer, snapped as it will land, red where
                // something may not stand.
                let delta = snapped_delta(
                    session,
                    Some(content),
                    (f64::from(at.x - a[0]), f64::from(at.y - a[1])),
                );
                let fits = move_fits(session, content, terrain.as_deref(), delta);
                let color = if fits.is_ok() {
                    Color32::from_rgb(255, 214, 120)
                } else {
                    Color32::from_rgb(240, 90, 80)
                };
                let keys = session
                    .scene
                    .as_ref()
                    .map(|s| s.keys.clone())
                    .unwrap_or_default();
                for (kind, id, x, z) in carried(session) {
                    let (nx, nz) = ((x + delta.0) as f32, (z + delta.1) as f32);
                    let y = crate::map::tools::ground_at(map, nx, nz);
                    let radius = if matches!(kind, Picked::Start | Picked::Base) {
                        8.0
                    } else {
                        3.0
                    };
                    ring(Vec3::new(nx, y, nz), radius, color);
                    // A base shows where it lands whole (its models stay till the drop).
                    if kind == Picked::Base {
                        if let Some(mut base) = map.base_of(&id).cloned() {
                            base.x += delta.0;
                            base.z += delta.1;
                            let to_screen = |q: Vec3| project(view_projection, rect, q);
                            let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
                            bases::draw(&painter, &to_screen, &ground, content, &base, color);
                        }
                    } else if let Some(i) = keys.iter().position(|k| k.0 == kind && k.1 == id) {
                        moved.push((i, Vec3::new(nx, y, nz)));
                    }
                }
                if let (Err(why), Some(at)) = (&fits, response.hover_pos()) {
                    reason(&painter, at, why);
                }
            }
            if op.tool.cellwise() {
                for q in &op.path {
                    let y = crate::map::tools::ground_at(map, q[0], q[1]);
                    ring(
                        Vec3::new(q[0], y, q[1]),
                        radius.max(0.5),
                        Color32::from_white_alpha(60),
                    );
                }
            }
            session.blocks.drag = Some(drag);
            // The map follows the drag (not for cuts and placements, which are clicks).
            if !matches!(
                op.tool,
                BlockTool::Place
                    | BlockTool::Cut
                    | BlockTool::Select
                    | BlockTool::Lights
                    | BlockTool::Detail
                    | BlockTool::Scatter
                    | BlockTool::Patch
            ) {
                live = Some(op.clone());
            }
        }
        (None, Some((c, p))) => match state.tool {
            BlockTool::Lights | BlockTool::Outline | BlockTool::River | BlockTool::Hill => {}
            BlockTool::Cells | BlockTool::Ground | BlockTool::Walls | BlockTool::Grass => {
                ring(p, radius.max(0.5), Color32::from_white_alpha(200))
            }
            BlockTool::Detail => ring(p, radius.max(0.15), Color32::from_white_alpha(200)),
            BlockTool::Scatter => ring(p, radius, Color32::from_white_alpha(200)),
            BlockTool::Patch => ring(p, radius, Color32::from_white_alpha(200)),
            // Place shows where it will land and what it puts down (its ghost), red with
            // the reason where it may not stand.
            BlockTool::Place => {
                let gold = Color32::from_rgb(255, 214, 120);
                let red = Color32::from_rgb(240, 90, 80);
                if let Some(content) = content {
                    let land = landing(content, &state.placing, [p.x, p.z], state.free);
                    // A base shows whole (D167): hall spot, fruit, gnaw spots, decal.
                    let base_ghost = match &state.placing {
                        Placing::MainBase(_) | Placing::Expansion => {
                            base_of_placing(session, content, &state.placing, land.x, land.z).ok()
                        }
                        _ => None,
                    };
                    let why = match &base_ghost {
                        Some(base) => terrain
                            .as_deref()
                            .and_then(|t| bases::problem(map, content, t, base)),
                        None => terrain
                            .as_deref()
                            .and_then(|t| problem(map, content, t, &state.placing, &land, &[])),
                    };
                    let color = if why.is_some() { red } else { gold };
                    let (x, z) = (land.x as f32, land.z as f32);
                    shown_turn = base_ghost.as_ref().map(|b| b.turn);
                    match (&base_ghost, land.footprint) {
                        (Some(base), _) => {
                            let to_screen = |q: Vec3| project(view_projection, rect, q);
                            let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
                            bases::draw(&painter, &to_screen, &ground, content, base, color);
                        }
                        (None, Some((w, h))) => {
                            ground_rect(x, z, w as f32, h as f32, color);
                        }
                        (None, None) => {
                            let y = crate::map::tools::ground_at(map, x, z);
                            ring(Vec3::new(x, y, z), 1.2, color);
                        }
                    }
                    let owner = match &state.placing {
                        Placing::MainBase(n) => Some(usize::from(n.saturating_sub(1))),
                        Placing::Definition(_)
                            if state.owner > 0
                                && state
                                    .catalog
                                    .find(&state.placing)
                                    .is_some_and(|e| !e.neutral) =>
                        {
                            Some(usize::from(state.owner - 1))
                        }
                        _ => None,
                    };
                    let degrees = match &state.placing {
                        Placing::MainBase(_) => base_ghost
                            .as_ref()
                            .map_or(0.0, |b| b.turn.hall_rotation() as f32),
                        _ => 0.0,
                    };
                    if let Some((_, scale)) = session.scene.as_ref().and_then(|s| s.ghost) {
                        let colors = session.scene.as_ref().map(|s| s.colors.clone());
                        let y = crate::map::tools::ground_at(map, x, z);
                        ghost = Some((
                            glam::Mat4::from_scale_rotation_translation(
                                Vec3::splat(scale as f32),
                                glam::Quat::from_rotation_y(degrees.to_radians()),
                                Vec3::new(x, y, z),
                            ),
                            owner.and_then(|o| colors?.get(o).copied()),
                            why.is_none(),
                        ));
                    }
                    if let (Some(why), Some(at)) = (&why, response.hover_pos()) {
                        reason(&painter, at, why);
                    }
                } else {
                    ring(p, 4.0, gold);
                }
            }
            // Select outlines what a click would pick: its model box, or a ring. Over
            // something locked (D175) and nothing else, its outline shows faint with a
            // lock beside the pointer: why a click picks nothing there.
            BlockTool::Select => {
                let (picked, count) = match (&ray, pointer) {
                    (Some(r), Some(q)) => {
                        let screen = picking::Screen {
                            view_projection,
                            rect,
                            pointer: q,
                        };
                        let (picked, list) = click_pick(session, r, Some(p), screen);
                        if list.len() > 1
                            && let Some(i) = picked
                                .as_ref()
                                .and_then(|k| list.iter().position(|c| c == k))
                        {
                            painter.text(
                                q + egui::vec2(14.0, -14.0),
                                egui::Align2::LEFT_BOTTOM,
                                format!("{} of {}", i + 1, list.len()),
                                egui::FontId::proportional(11.0),
                                Color32::from_white_alpha(200),
                            );
                        }
                        (picked, list.len())
                    }
                    _ => (None, 0),
                };
                hovered_pick = Some((picked.clone(), count));
                if picked.is_none()
                    && let Some(ray) = &ray
                    && let Some((kind, id)) = picking::under_any(session, ray, Some(p))
                    && lock::is_locked(map, kind, &id)
                {
                    let faint = Color32::from_white_alpha(60);
                    if let Some(b) = picking::of(picking::boxes(session), kind, &id) {
                        wire(b, faint);
                    } else if let Some((x, z)) = selection_at(map, kind, &id) {
                        let y = crate::map::tools::ground_at(map, x as f32, z as f32);
                        ring(Vec3::new(x as f32, y, z as f32), 3.0, faint);
                    }
                    if let Some(at) = response.hover_pos() {
                        lock::mark(&painter, at);
                    }
                }
                if let Some((kind, id)) = picked {
                    if let Some(b) = picking::of(picking::boxes(session), kind, &id) {
                        wire(b, Color32::from_white_alpha(170));
                    } else if let Some((x, z)) = selection_at(map, kind, &id) {
                        let y = crate::map::tools::ground_at(map, x as f32, z as f32);
                        let radius = if matches!(kind, Picked::Start | Picked::Base) {
                            8.0
                        } else {
                            3.0
                        };
                        ring(
                            Vec3::new(x as f32, y, z as f32),
                            radius,
                            Color32::from_white_alpha(170),
                        );
                    }
                }
            }
            // Ramp (D160) locks onto the nearest spot on a cliff's edge where its ramp fits
            // and shows the ground it would make; red with the reason where none fits.
            // Shift shows the ramp a click takes away.
            BlockTool::Ramp => {
                let to_screen = |q: Vec3| project(view_projection, rect, q);
                let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
                if shift {
                    match blocks.ramp_under(p.x, p.z) {
                        Some(i) => ramps::draw(
                            &painter,
                            &to_screen,
                            &ground,
                            &blocks,
                            &blocks.ramps[i],
                            ramps::Mode::Refused,
                        ),
                        // An old ramp of blocks (D140).
                        None => {
                            ramp::preview(
                                &painter,
                                &to_screen,
                                &blocks,
                                ramp::Stamp::default(),
                                [p.x, p.z],
                                true,
                                symmetry,
                                map_size,
                            );
                        }
                    }
                } else if let Some(i) = blocks.ramp_under(p.x, p.z) {
                    // Over a ramp: a click holds it.
                    ramps::draw(
                        &painter,
                        &to_screen,
                        &ground,
                        &blocks,
                        &blocks.ramps[i],
                        ramps::Mode::Selected,
                    );
                } else if let Some((id, k)) = outlines::ramp_under(&blocks, [p.x, p.z])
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
                    layout::band(
                        &painter,
                        &on_ground,
                        &r.frame(o),
                        Color32::from_rgba_unmultiplied(255, 214, 120, 40),
                        Line::new(2.0, Color32::from_rgb(255, 214, 120)),
                    );
                } else {
                    let key = (
                        ((p.x * 2.0).floor() as i32, (p.z * 2.0).floor() as i32),
                        state.ramp,
                        session.loaded_at,
                    );
                    let found = match &state.ramp_hover {
                        Some(hover) if hover.key == key => hover.found.clone(),
                        _ => ramps::locate(&blocks, [p.x, p.z], state.ramp),
                    };
                    match &found {
                        Some((r, fits)) => {
                            let mode = if fits.is_ok() {
                                ramps::Mode::Fits
                            } else {
                                ramps::Mode::Refused
                            };
                            ramps::draw(&painter, &to_screen, &ground, &blocks, r, mode);
                            if fits.is_ok() && symmetry != Symmetry::None {
                                let twin = ramps::mirrored(r, symmetry, map_size);
                                ramps::draw(
                                    &painter,
                                    &to_screen,
                                    &ground,
                                    &blocks,
                                    &twin,
                                    ramps::Mode::Selected,
                                );
                            }
                            ramp_note = fits.clone().err();
                        }
                        None => ramp_note = Some("No cliff edge near".into()),
                    }
                    ramp_hover = Some(RampHover { key, found });
                    if let (Some(why), Some(at)) = (&ramp_note, response.hover_pos()) {
                        reason(&painter, at, why);
                    }
                }
            }
            _ if strokes => {
                op.from = c;
                op.to = c;
                op.path = vec![[p.x, p.z]];
                preview(&op, Color32::from_white_alpha(200));
                shown = Some(op.clone());
            }
            _ => {
                outline(c, c, Color32::from_white_alpha(200));
                op.from = c;
                op.to = c;
                op.path = vec![[p.x, p.z]];
                shown = Some(op.clone());
            }
        },
        _ => {}
    }
    // Shape draws the sculpted ground round the brush: contours every half metre over the
    // level, and where a house could not stand (its ground varying by more than a metre).
    if session.blocks.tool == BlockTool::Shape
        && session.blocks.contours
        && let Some((_, p)) = column
        && let Some(cm) = blocks.shape.as_ref()
    {
        let reach = session.blocks.shape_radius.max(1.0) + 24.0;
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
            canopy_content::map::shape::bilinear_cm(cm, corners, i64::from(vx), i64::from(vz))
                as f32
                / 100.0
        };
        let world = |vx: f32, vz: f32| {
            let (x, z) = (vx - halo, vz - halo);
            Vec3::new(x, crate::map::tools::ground_at(map, x, z) + 0.06, z)
        };
        let fade = |at: Vec3| (1.0 - Vec2::new(at.x - p.x, at.z - p.z).length() / reach).max(0.0);
        // Houses (8 cells) on the building lattice that the ground refuses.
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
                    let points: Vec<_> = quad
                        .iter()
                        .filter_map(|&q| project(view_projection, rect, q))
                        .collect();
                    if points.len() == 4 && alpha > 0.0 {
                        painter.add(egui::Shape::convex_polygon(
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
                        if let (Some(a), Some(b)) = (
                            project(view_projection, rect, pair[0]),
                            project(view_projection, rect, pair[1]),
                        ) && alpha > 0.0
                        {
                            // Pale blue over the level, deeper blue under it; every
                            // second metre stronger.
                            let strong = (level / 2.0).fract().abs() < 1e-3;
                            let (r, g) = if level > 0.0 { (150, 210) } else { (70, 130) };
                            let color = Color32::from_rgba_unmultiplied(
                                r,
                                g,
                                255,
                                ((if strong { 220.0 } else { 120.0 }) * alpha) as u8,
                            );
                            painter.line_segment([a, b], Line::new(1.0, color));
                        }
                    }
                }
            }
        }
    }
    // Slope says what the stroke under way (or under the pointer) would do: widen to a
    // climbable width, or refuse.
    if session.blocks.tool == BlockTool::Slope {
        session.blocks.slope_note = shown.as_ref().and_then(|o| {
            let mut trial = blocks.clone();
            slope::stroke(&mut trial, o).note
        });
    }
    session.overlay.ghost = ghost;
    session.overlay.moved = std::mem::take(&mut moved);
    session.blocks.ramp_note = ramp_note;
    if ramp_hover.is_some() {
        session.blocks.ramp_hover = ramp_hover;
    }
    let (hovered, count) = hovered_pick.unwrap_or_default();
    session.blocks.hovered = hovered;
    session.blocks.hovered_count = count;
    // The mirror's twin of what the pointer would change.
    if symmetry != Symmetry::None
        && let Some(o) = &shown
    {
        let twin = symmetry.op(o, map_size, side);
        let faint = Color32::from_rgba_unmultiplied(255, 214, 120, 110);
        if twin.tool.cellwise() {
            for q in &twin.path {
                let y = crate::map::tools::ground_at(map, q[0], q[1]);
                ring(Vec3::new(q[0], y, q[1]), radius.max(0.5), faint);
            }
        } else if strokes {
            preview(&twin, faint);
        } else {
            outline(twin.from, twin.to, faint);
        }
    }
    if symmetry != Symmetry::None
        && matches!(session.blocks.tool, BlockTool::Detail | BlockTool::Scatter)
        && let Some((_, p)) = column
    {
        let q = symmetry.point([p.x, p.z], map_size);
        ring(
            Vec3::new(q[0], 0.0, q[1]),
            radius.max(0.15),
            Color32::from_rgba_unmultiplied(255, 214, 120, 110),
        );
    }

    // What the hovered brush would lay, before a click.
    let hovered = column
        .map(|(_, p)| p)
        .filter(|_| session.blocks.drag.is_none() && plan.is_none());
    let to_screen = |q: Vec3| project(view_projection, rect, q);
    session.overlay.ghosts = brush_preview::hover(
        session, content, &blocks, &painter, &to_screen, hovered, shift,
    );
    // Ramp is a stamp: no drag, a click (or a press let go) lays it where it shows.
    let stamping = session.blocks.tool == BlockTool::Ramp;
    // The Outline, River and Hill tools take their own clicks and drags (`outlines::show`,
    // `curve::show`).
    let outlining = matches!(
        session.blocks.tool,
        BlockTool::Outline | BlockTool::River | BlockTool::Hill
    );
    if response.drag_started_by(egui::PointerButton::Primary)
        && !stamping
        && !outlining
        && !session.blocks.dismissing
        && let Some((c, p)) = column
    {
        // A drag begins where the button went down, not where it has moved to by the
        // time it counts as a drag: what was pressed on is what moves.
        let origin = input.pointer.press_origin();
        let (c, p) = origin
            .and_then(|o| pick_at(session, o))
            .map_or((c, p), |o| (blocks.column_at(o.x, o.z), o));
        // Select: a drag that begins on the selection (by the ray, or near it on screen;
        // whatever else lies there too) takes hold of it where the ray meets it.
        let grab = origin
            .filter(|_| session.blocks.tool == BlockTool::Select)
            .and_then(|o| {
                let ray = ray_at(o);
                let screen = picking::Screen {
                    view_projection,
                    rect,
                    pointer: o,
                };
                let item = picking::candidates(session, &ray, Some(p), Some(screen))
                    .into_iter()
                    .find(|c| session.blocks.selection.contains(c))?;
                let held = picking::of(picking::boxes(session), item.0, &item.1)
                    .and_then(|b| b.hit(&ray))
                    .map(|t| ray.at(t).y);
                Some(held.unwrap_or(p.y))
            });
        let start = grab
            .zip(origin)
            .and_then(|(y, o)| ray_at(o).on_plane(y))
            .map_or([p.x, p.z], |q| [q.x, q.z]);
        // Patch: a drag from the held patch's handle moves it.
        if session.blocks.tool == BlockTool::Patch {
            session.blocks.patch.moving = patch::on_handle(session, [p.x, p.z]);
        }
        session.blocks.drag = Some(Drag {
            from: c,
            to: c,
            path: vec![start],
            grab,
        });
    }
    let mut finished = None;
    if response.drag_stopped_by(egui::PointerButton::Primary) && !stamping && !outlining {
        finished = session.blocks.drag.take();
    } else if (response.clicked_by(egui::PointerButton::Primary)
        || (stamping && response.drag_stopped_by(egui::PointerButton::Primary)))
        && !outlining
        && !session.blocks.dismissing
        && let Some((c, p)) = column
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
        session.blocks.scatter.preview = None;
    }
    if let Some(drag) = finished {
        session.blocks.shown = restore_keeping(session);
        let grabbed = drag.grab.is_some();
        op.from = drag.from;
        op.to = drag.to;
        op.path = drag.path;
        if op.tool == BlockTool::Select {
            let moved = match (op.path.first(), op.path.last()) {
                (Some(a), Some(b)) if op.path.len() > 1 => {
                    Some((f64::from(b[0] - a[0]), f64::from(b[1] - a[1])))
                }
                _ => None,
            };
            let adding = input.modifiers.shift;
            match (moved, docs) {
                // A drag that begins on the selection moves all of it.
                (Some(delta), Some(docs)) if grabbed => {
                    let snapped = snapped_delta(session, content, delta);
                    let fits = match content {
                        Some(content) => move_fits(session, content, terrain.as_deref(), snapped),
                        None => Ok(()),
                    };
                    // Where something may not stand, the move does not happen.
                    if fits.is_ok() {
                        let commands = move_all(session, content, docs, snapped);
                        if !commands.is_empty() {
                            out.edits.push(step(session, "Move", commands));
                        }
                    }
                }
                // Any other drag selects what stands in its rectangle.
                (Some(_), _) => {
                    if let (Some(a), Some(b), Some(map)) =
                        (op.path.first(), op.path.last(), session.map.as_ref())
                    {
                        let corner = |p: &[f32; 2]| {
                            let y = crate::map::tools::ground_at(map, p[0], p[1]);
                            project(view_projection, rect, Vec3::new(p[0], y, p[1]))
                        };
                        if let (Some(a), Some(b)) = (corner(a), corner(b)) {
                            // What has a model box is in when its middle is, as seen;
                            // anything else by where it stands on the ground.
                            let area = Rect::from_two_pos(a, b);
                            let boxes = picking::boxes(session);
                            let locked = lock::locked(map);
                            let inside: Vec<(Picked, String)> = placed(map)
                                .into_iter()
                                .filter(|(kind, id, _, _)| !locked.contains(&(*kind, id.clone())))
                                .filter(|(kind, id, x, z)| {
                                    let at = match picking::of(boxes, *kind, id) {
                                        Some(b) => b.centre(),
                                        None => {
                                            let (x, z) = (*x as f32, *z as f32);
                                            Vec3::new(x, crate::map::tools::ground_at(map, x, z), z)
                                        }
                                    };
                                    project(view_projection, rect, at)
                                        .is_some_and(|p| area.contains(p))
                                })
                                .map(|(kind, id, _, _)| (kind, id))
                                .collect();
                            if !adding {
                                session.blocks.selection.clear();
                            }
                            for item in inside {
                                if !session.blocks.selection.contains(&item) {
                                    session.blocks.selection.push(item);
                                }
                            }
                        }
                    }
                }
                // A click picks what is nearest (a camera by its body too); Shift adds
                // it or takes it away.
                _ => {
                    if let Some(at) = op.path.first() {
                        // Where the click was (the press is over by now, so its origin
                        // is gone): a camera's body there, else what the ray meets first.
                        // A click again where the last one landed takes the next of what
                        // lies there (Shift adds the first).
                        let clicked = input.pointer.interact_pos();
                        let picked = match clicked {
                            Some(o) => {
                                let screen = picking::Screen {
                                    view_projection,
                                    rect,
                                    pointer: o,
                                };
                                let (picked, list) =
                                    click_pick(session, &ray_at(o), pick_at(session, o), screen);
                                session.blocks.last_click = Some(o);
                                if adding {
                                    list.first().cloned()
                                } else {
                                    picked
                                }
                            }
                            None => crate::map::view::nearest_where(
                                session,
                                at[0],
                                at[1],
                                |kind, id| {
                                    session
                                        .map
                                        .as_ref()
                                        .is_none_or(|m| !lock::is_locked(m, kind, id))
                                },
                            ),
                        };
                        // A patch's piece picks its patch, whole (D169; Alt: the piece).
                        let picked = patch::claim(session, picked, input.modifiers.alt);
                        // Nothing else there: a ramp by its ground (D160).
                        let ramp = picked
                            .is_none()
                            .then(|| blocks.ramp_under(at[0], at[1]))
                            .flatten();
                        // In Layout, a ramp on an outline: the Outlines tool holds it (D191).
                        let edge_ramp = (picked.is_none() && ramp.is_none() && layout_mode)
                            .then(|| outlines::ramp_under(&blocks, *at))
                            .flatten();
                        if !adding || ramp.is_some() {
                            session.blocks.ramp_selected = ramp;
                            session.blocks.ramp_refused = None;
                        }
                        let selection = &mut session.blocks.selection;
                        if ramp.is_some() {
                            selection.clear();
                        }
                        match picked {
                            Some(item) if adding => match selection.iter().position(|s| *s == item)
                            {
                                Some(i) => {
                                    selection.remove(i);
                                }
                                None => selection.push(item),
                            },
                            Some(item) => *selection = vec![item],
                            None if !adding => selection.clear(),
                            None => {}
                        }
                        if let Some((id, k)) = edge_ramp {
                            session.blocks.selection.clear();
                            outlines::hold_ramp(session, &id, k);
                        }
                    }
                }
            }
        } else if op.tool == BlockTool::Patch {
            // A click picks a patch; a stroke paints, cuts or moves the held one.
            if let (Some(content), Some(docs)) = (content, docs) {
                out.edits
                    .extend(patch::finish(session, content, docs, &op.path, shift));
            }
        } else if op.tool == BlockTool::Scatter {
            // The stroke becomes one step of scenery.
            if let (Some(content), Some(docs)) = (content, docs) {
                out.edits
                    .extend(scatter::finish(session, content, docs, &op.path, shift));
            }
        } else if op.tool == BlockTool::Detail {
            // The stroke becomes a step; without the map's documents it is given up.
            let pointer = column.map(|(_, p)| [p.x, p.z]).or(op.path.last().copied());
            match (docs, pointer) {
                (Some(docs), Some(pointer)) if dressed => {
                    out.edits.extend(detail::finish(
                        session,
                        docs.details,
                        &op.path,
                        pointer,
                        shift,
                    ));
                }
                _ => detail::abandon(session),
            }
        } else if op.tool == BlockTool::Lights {
            // A click picks the nearest light, a drag every light in its box.
            // Where the drag began and ended on the ground, on the screen (as Select's box).
            let screen = |p: Option<&[f32; 2]>| {
                let (p, map) = (p?, session.map.as_ref()?);
                let y = crate::map::tools::ground_at(map, p[0], p[1]);
                project(view_projection, rect, Vec3::new(p[0], y, p[1]))
            };
            let (from, to) = (screen(op.path.first()), screen(op.path.last()));
            if let (Some(from), Some(to)) = (from, to) {
                lights::pick(
                    session,
                    content,
                    view_projection,
                    rect,
                    from,
                    to,
                    op.path.len() > 1,
                    input.modifiers.shift,
                );
            }
        } else if op.tool == BlockTool::Place {
            if let (Some(content), Some(docs), Some(&at)) = (content, docs, op.path.first()) {
                let placing = session.blocks.placing.clone();
                let owner = session.blocks.owner;
                let loaded = session.loaded_at;
                // Where it may not stand, nothing is placed (the ghost says why).
                let land = landing(content, &placing, at, session.blocks.free);
                let fits = match (session.map.as_ref(), terrain.as_deref()) {
                    (Some(map), Some(t)) => {
                        problem(map, content, t, &placing, &land, &[]).is_none()
                    }
                    _ => true,
                };
                if fits {
                    out.edits
                        .extend(place(session, content, docs, &placing, owner, at));
                }
                if fits && symmetry != Symmetry::None && placing != Placing::Camera {
                    // The mirror's twin: the next player's start, or the next player's
                    // unit or building.
                    let next = |n: u8| n % 8 + 1;
                    session.blocks.twin = Some(Twin {
                        placing: match placing {
                            Placing::MainBase(n) => Placing::MainBase(next(n)),
                            other => other,
                        },
                        // The mirror of where the first landed (not of the pointer),
                        // so the twin snaps to the true mirror.
                        at: symmetry.point([land.x as f32, land.z as f32], map_size),
                        owner: if owner == 0 { 0 } else { next(owner) },
                        after: loaded,
                    });
                }
            }
        } else if op.tool == BlockTool::Ramp {
            // A click lays the ramp where it shows; Shift takes the ramp under the pointer
            // away (an old ramp of blocks, D140, when no ramp object is there).
            if let Some(&at) = op.path.first() {
                if shift {
                    match blocks.ramp_under(at[0], at[1]) {
                        Some(i) => out.edits.extend(remove_ramp(session, i)),
                        None => {
                            op.reverse = true;
                            op.point = Some(at);
                            out.edits.extend(apply(session, &op));
                        }
                    }
                } else if let Some(i) = blocks.ramp_under(at[0], at[1]) {
                    // A click on a ramp holds it instead of laying another.
                    session.blocks.ramp_selected = Some(i);
                    session.blocks.ramp_refused = None;
                } else if let Some((id, k)) = outlines::ramp_under(&blocks, at) {
                    outlines::hold_ramp(session, &id, k);
                } else if let Some((r, Ok(_))) = ramps::locate(&blocks, at, session.blocks.ramp) {
                    session.blocks.ramp_selected = None;
                    out.edits.extend(place_ramp(session, r));
                }
            }
        } else {
            out.edits.extend(apply(session, &op));
        }
        session.blocks.shown = None;
    }
    if outlining && let Some(map) = session.map.as_ref() {
        let map = map.clone();
        let to_screen = |q: Vec3| project(view_projection, rect, q);
        let ground = |x: f32, z: f32| crate::map::tools::ground_at(&map, x, z);
        let view = outlines::View {
            painter: &painter,
            to_screen: &to_screen,
            ground: &ground,
            response: &response,
            input: &input,
            at: column.map(|(_, p)| [p.x, p.z]),
            keys: response.hovered() && !ui.ctx().egui_wants_keyboard_input(),
            dismissing: session.blocks.dismissing,
        };
        out.edits.extend(match session.blocks.tool {
            BlockTool::River => curve::show::<canopy_content::map::curves::River>(session, &view),
            BlockTool::Hill => curve::show::<canopy_content::map::curves::Hill>(session, &view),
            _ => outlines::show(session, &view),
        });
    }
    // A placement's twin, once the map has taken the first.
    if let Some(twin) = session.blocks.twin.clone()
        && let (Some(content), Some(docs)) = (content, docs)
        && session.loaded_at != twin.after
        && out.edits.is_empty()
    {
        session.blocks.twin = None;
        let land = landing(content, &twin.placing, twin.at, session.blocks.free);
        let terrain = sim_terrain(session, content);
        let fits = match (session.map.as_ref(), terrain.as_deref()) {
            (Some(map), Some(t)) => problem(map, content, t, &twin.placing, &land, &[]).is_none(),
            _ => true,
        };
        if fits {
            out.edits.extend(place(
                session,
                content,
                docs,
                &twin.placing,
                twin.owner,
                twin.at,
            ));
        }
    }
    // A right click (without moving: a right drag pans) on something opens its menu:
    // Lock or Unlock (D175). It finds locked things too.
    if response.secondary_clicked() && session.blocks.drag.is_none() {
        let at = input.pointer.interact_pos().or(pointer);
        session.blocks.context = at.and_then(|o| {
            let ray = ray_at(o);
            picking::under_any(session, &ray, pick_at(session, o))
        });
    }
    if let Some((kind, id)) = session.blocks.context.clone() {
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
        if let (Some(lock_it), Some(docs)) = (chosen, docs) {
            out.edits
                .extend(lock::set(session, docs, kind, &id, lock_it));
            // A locked thing leaves the selection: nothing moves it by accident.
            if lock_it {
                session
                    .blocks
                    .selection
                    .retain(|s| *s != (kind, id.clone()));
            }
        }
        if shown.is_none() || chosen.is_some() {
            session.blocks.context = None;
        }
    }
    // The rectangle a Select drag is drawing.
    if session.blocks.tool == BlockTool::Select
        && let (Some(drag), Some(map), Some(pointer)) = (
            session.blocks.drag.as_ref(),
            session.map.as_ref(),
            response.hover_pos().or(response.interact_pointer_pos()),
        )
        && let Some(a) = drag.path.first()
        && drag.grab.is_none()
    {
        let y = crate::map::tools::ground_at(map, a[0], a[1]);
        if let Some(start) = project(view_projection, rect, Vec3::new(a[0], y, a[1])) {
            let area = Rect::from_two_pos(start, pointer);
            painter.rect(
                area,
                2,
                Color32::from_rgba_unmultiplied(255, 214, 120, 18),
                Line::new(1.0, Color32::from_rgb(255, 214, 120)),
                egui::StrokeKind::Inside,
            );
        }
    }
    if let Some((c, p)) = column
        && let Some(b) = blocks.get(c.0, c.1)
    {
        let mut text = format!("level {}  ·  {}", b.level, b.kind.name());
        if b.kind == BlockKind::Ramp && b.ramp > 0 {
            text += &format!("  ·  falls {}", ramp::falls(b.ramp));
        }
        if let Some(i) = blocks.ramp_under(p.x, p.z) {
            text += &format!("  ·  ramp falls {}", blocks.ramps[i].fall.name());
        }
        painter.text(
            rect.left_top() + egui::vec2(12.0, 12.0),
            egui::Align2::LEFT_TOP,
            text,
            egui::FontId::proportional(12.0),
            TEXT,
        );
    }
    // The Patch tool: every patch's outline, the held one with its handle; Delete takes
    // it away with everything it made, Escape lets it go.
    if session.blocks.tool == BlockTool::Patch
        && let Some(map) = session.map.as_ref()
    {
        let to_screen = |q: Vec3| project(view_projection, rect, q);
        let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
        patch::draw(&painter, session, &to_screen, &ground, patch_shown.as_ref());
        if response.hovered() && !ui.ctx().egui_wants_keyboard_input() {
            if input.key_pressed(egui::Key::Escape) {
                patch::select(session, None);
            } else if (input.key_pressed(egui::Key::Delete)
                || input.key_pressed(egui::Key::Backspace))
                && let (Some(content), Some(docs)) = (content, docs)
            {
                out.edits.extend(patch::delete(session, content, docs));
            }
        }
    }
    // A selected ramp (Select's or Ramp's): its outline on its ground; Delete takes it
    // away, the cliff standing as before; Escape lets it go.
    if matches!(session.blocks.tool, BlockTool::Select | BlockTool::Ramp)
        && let Some(i) = session.blocks.ramp_selected
    {
        if i < blocks.ramps.len() {
            let to_screen = |q: Vec3| project(view_projection, rect, q);
            if let Some(map) = session.map.as_ref() {
                let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
                ramps::outline(&painter, &to_screen, &ground, &blocks, i);
            }
            if response.hovered()
                && !ui.ctx().egui_wants_keyboard_input()
                && (input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace))
            {
                out.edits.extend(remove_ramp(session, i));
                session.blocks.ramp_selected = None;
            } else if response.hovered()
                && !ui.ctx().egui_wants_keyboard_input()
                && input.key_pressed(egui::Key::Escape)
            {
                session.blocks.ramp_selected = None;
            }
        } else {
            session.blocks.ramp_selected = None;
        }
    }
    // The selection: a ring round each, the name of one alone; Delete takes it away (a
    // camp member its camp).
    if session.blocks.tool == BlockTool::Select && !session.blocks.selection.is_empty() {
        let mut kept = Vec::new();
        if let Some(map) = session.map.as_ref() {
            kept = selection_rings(&painter, session, map, view_projection, rect);
            // Layout's split view shows it in its other pane too, seen as that pane sees.
            if layout_mode && let Some((left, right)) = panes {
                let (other, projection) = if plan_mode {
                    let ground = crate::map::tools::ground_at(
                        map,
                        session.camera.focus[0],
                        session.camera.focus[1],
                    );
                    let aspect = right.width() / right.height().max(1.0);
                    (right, matrices(&session.camera, ground, aspect).2)
                } else {
                    (left, session.blocks.layout.plan.matrices(left).1)
                };
                selection_rings(&ui.painter_at(other), session, map, projection, other);
            }
        }
        session.blocks.selection = kept;
        if response.hovered()
            && !ui.ctx().egui_wants_keyboard_input()
            && (input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace))
            && let Some(docs) = docs
        {
            let commands = crate::map::view::delete_all(session, docs, &session.blocks.selection);
            if !commands.is_empty() {
                out.edits.push(step(session, "Delete", commands));
                session.blocks.selection.clear();
            }
        } else if response.hovered()
            && !ui.ctx().egui_wants_keyboard_input()
            && input.key_pressed(egui::Key::Escape)
        {
            // Escape lets the selection go, as every tool lets go what it holds.
            session.blocks.selection.clear();
        }
        nudge(
            ui,
            &response,
            &input,
            session,
            content,
            docs,
            terrain.as_deref(),
            &mut out.edits,
        );
    }
    // A refused nudge says why for a moment.
    if let Some((why, at)) = session.blocks.refused.clone() {
        if input.time - at < 2.5 && session.blocks.tool == BlockTool::Select {
            reason(&painter, pointer.unwrap_or(rect.center()), &why);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        } else {
            session.blocks.refused = None;
        }
    }
    // The mission's cameras, with their frustums.
    if let Some(map) = session.map.as_ref() {
        cameras::draw(
            &painter,
            view_projection,
            rect,
            map,
            &session.blocks.selection,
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
        &painter,
        view_projection,
        rect,
        column.map(|(_, p)| p),
        dragging,
    );
    // The playable area: a strong line round it, on the ground, and its size at a corner.
    if let Some(map) = session.map.as_ref() {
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
                match project(view_projection, rect, Vec3::new(x, y, z)) {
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
            painter.add(egui::Shape::line(
                l.clone(),
                Line::new(5.0, Color32::from_black_alpha(150)),
            ));
            painter.add(egui::Shape::line(
                l,
                Line::new(2.5, Color32::from_rgb(255, 214, 120)),
            ));
        }
        if let Some(p) = project(
            view_projection,
            rect,
            Vec3::new(x0, crate::map::tools::ground_at(map, x0, z0) + 0.25, z0),
        ) && rect.contains(p)
        {
            painter.text(
                p + egui::vec2(6.0, -6.0),
                egui::Align2::LEFT_BOTTOM,
                format!("playable {} × {}", area.width, area.height),
                egui::FontId::proportional(11.0),
                Color32::from_rgb(255, 214, 120),
            );
        }
    }
    // The tool strips, floating over the foot of the view.
    if let (Some(start), Some((left, right))) = (mirror_from, panes) {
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
    if shown_turn.is_some() {
        session.tools.shown = shown_turn;
    }
    if let Some(by) = turn
        && let Some(edit) = turn_selection(session, content, docs, by, input.time)
    {
        out.edits.push(edit);
    }
    // The toolbar at the left of the view, the view switch at its top (D142).
    let root = session.root.clone();
    toolbar::show(ui.ctx(), &mut session.blocks, &root, full);
    strip::view_bar(ui.ctx(), session, full);
    if let Some(docs) = docs {
        out.edits.extend(script::window(ui.ctx(), session, docs));
    }
    // The Ground textures window (D171): over the generated world, which it changes.
    if std::mem::take(&mut session.blocks.open_ground) {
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
    if session.blocks.selection != held
        && !session.blocks.selection.is_empty()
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
    if std::mem::take(&mut session.blocks.restage) {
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
