//! The chosen tool's settings in the map panel (D142): its brush, the kinds it lays
//! down, what Place puts down, each laid out down the panel under the toolbar's
//! subtool; and the view switch floating at the top of the view (the blocks, the
//! generated world, both side by side). Kinds, pieces and what Place puts down are
//! shown as grids of their pictures.

use super::catalog::{Entry, Section};
use super::palette::{Choice, Palette};
use super::toolbar::Sub;
use super::{BlockTool, Placing, View, mesh};
use crate::icons::{self, Icon};
use crate::map::Session;
use crate::theme::*;
use canopy_content::map::blocks::{Block, BlockKind};
use egui::{Align2, Color32, FontId, Id, Order, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

/// A floating, bordered strip.
pub(super) fn frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .shadow(egui::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(140),
        })
}

/// One of Ramp's eight directions: an arrow pointing the way the ramp falls (downhill),
/// north up as the map is drawn.
fn fall_button(ui: &mut Ui, dir: u8, on: bool, name: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let label = format!("Falls {name}");
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, &label));
    let hovered = response.hovered();
    let painter = ui.painter();
    if on {
        painter.rect(
            rect,
            6,
            ACCENT_FILL,
            Stroke::new(1.0, ACCENT),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        painter.rect_filled(rect, 6, SELECTED);
    } else {
        painter.rect_stroke(rect, 6, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
    }
    let color = if on {
        ACCENT_TEXT
    } else if hovered {
        TEXT
    } else {
        MUTED
    };
    let (dx, dz) = canopy_content::map::blocks::RAMP_DIRECTIONS[usize::from(dir - 1)];
    let way = vec2(dx as f32, dz as f32).normalized() * 16.0;
    painter.arrow(rect.center() - way * 0.5, way, Stroke::new(1.8, color));
    response.on_hover_text(label).clicked()
}

/// A segment of a choice.
fn segment(ui: &mut Ui, on: bool, text: &str) -> bool {
    ui.selectable_label(on, RichText::new(text).size(12.0))
        .clicked()
}

/// A row of segments, wrapping; the one clicked.
fn segments<T: Copy + PartialEq>(ui: &mut Ui, current: T, options: &[(T, &str)]) -> Option<T> {
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for &(value, name) in options {
            if segment(ui, current == value, name) {
                chosen = Some(value);
            }
        }
    });
    chosen
}

/// A switch or choice with its icon and name, the chosen one in the accent.
pub(super) fn toggle(ui: &mut Ui, icon: Icon, label: &str, on: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(12.0), TEXT);
    let size = vec2(8.0 + 16.0 + 6.0 + galley.size().x + 10.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, label));
    let hovered = response.hovered();
    let painter = ui.painter();
    let (fill, stroke) = if on {
        (ACCENT_FILL, ACCENT)
    } else if hovered {
        (SELECTED, CONTROL)
    } else {
        (RAISED, BORDER)
    };
    painter.rect(
        rect,
        6,
        fill,
        Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    let color = if on {
        ACCENT_TEXT
    } else if hovered {
        TEXT
    } else {
        SOFT
    };
    icons::paint(
        painter,
        icons::square(pos2(rect.left() + 8.0 + 8.0, rect.center().y), 16.0),
        icon,
        color,
    );
    painter.text(
        pos2(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        color,
    );
    response
}

/// A row of [`toggle`]s, wrapping; the one clicked.
fn tools_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: T,
    options: &[(T, Icon, &str)],
) -> Option<T> {
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for &(value, icon, name) in options {
            if toggle(ui, icon, name, current == value).clicked() {
                chosen = Some(value);
            }
        }
    });
    chosen
}

/// A titled group of settings.
fn section(ui: &mut Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(crate::widgets::eyebrow(title));
    ui.add_space(4.0);
}

fn note(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).size(11.5).color(MUTED));
}

/// The panel's title: the category over the subtool's name.
pub(super) fn heading(ui: &mut Ui, over: &str, title: &str) {
    ui.label(
        RichText::new(over.to_uppercase())
            .size(9.0)
            .color(ACCENT_TEXT)
            .extra_letter_spacing(1.1),
    );
    ui.label(RichText::new(title).size(15.0).color(TEXT).strong());
}

/// A block kind's colour in the block view, for its swatch.
fn swatch(kind: BlockKind) -> Color32 {
    let c = mesh::color(Block {
        level: 2,
        kind,
        ..Block::default()
    });
    let s = |v: f32| (v.powf(1.0 / 2.2) * 255.0) as u8;
    Color32::from_rgb(s(c[0]), s(c[1]), s(c[2]))
}

/// One choice a grid offers.
struct Pick {
    choice: Choice,
    name: String,
}

/// The kinds Kinds (`water` false) or Water lays down.
fn kind_picks(water: bool) -> Vec<Pick> {
    BlockKind::ALL
        .iter()
        .filter(|k| !k.sloped() && super::toolbar::watery(**k) == water)
        .map(|k| Pick {
            choice: Choice::Kind(*k),
            name: k.name().to_string(),
        })
        .collect()
}

/// `choice`'s picture in `rect`: its texture or portrait, else its colour in the block
/// view (water, or a biome without the texture).
fn picture(ui: &Ui, palette: &mut Palette, rect: Rect, choice: Choice) {
    let radius = (rect.width() * 0.12).clamp(3.0, 6.0) as u8;
    // A ground detail lies on the biome's ground.
    if matches!(choice, Choice::Piece(..) | Choice::Mix(..)) {
        picture(ui, palette, rect, Choice::Kind(BlockKind::Ground));
    }
    if let Some(texture) = palette.texture(ui.ctx(), choice) {
        egui::Image::from_texture((texture, rect.size()))
            .corner_radius(radius)
            .paint_at(ui, rect);
        return;
    }
    let painter = ui.painter();
    match choice {
        Choice::Kind(kind) => {
            painter.rect_filled(rect, radius, swatch(kind));
            if matches!(kind, BlockKind::Shallow | BlockKind::Deep) {
                // A few ripples.
                let light = Color32::from_white_alpha(46);
                for (i, (x, y)) in [(0.3, 0.32), (0.62, 0.55), (0.36, 0.76)].iter().enumerate() {
                    let c = rect.lerp_inside(vec2(*x, *y));
                    let half = rect.width() * (0.16 - i as f32 * 0.03);
                    painter.line_segment(
                        [c - vec2(half, 0.0), c + vec2(half, 0.0)],
                        Stroke::new((rect.width() / 40.0).max(1.0), light),
                    );
                }
            }
        }
        Choice::Eraser => {
            painter.rect_filled(rect, radius, RAISED);
            crate::icons::paint(
                painter,
                rect.shrink(rect.width() * 0.22),
                Icon::Eraser,
                SOFT,
            );
        }
        Choice::Piece(..) | Choice::Mix(..) => {}
    }
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, Color32::from_black_alpha(60)),
        egui::StrokeKind::Inside,
    );
}

/// The width of a tile in a grid of `columns` filling the panel.
fn tile_width(ui: &Ui, columns: usize) -> f32 {
    ((ui.available_width() - 4.0 * (columns as f32 - 1.0)) / columns as f32).floor()
}

/// A grid of choices with their pictures and names; the one clicked.
fn tiles(
    ui: &mut Ui,
    palette: &mut Palette,
    salt: &str,
    current: Choice,
    picks: &[Pick],
) -> Option<Choice> {
    let mut chosen = None;
    let columns = 3;
    let width = tile_width(ui, columns);
    egui::Grid::new(("tool-tiles", salt))
        .spacing(vec2(4.0, 4.0))
        .show(ui, |ui| {
            for (i, pick) in picks.iter().enumerate() {
                if tile(ui, palette, pick, pick.choice == current, width) {
                    chosen = Some(pick.choice);
                }
                if i % columns == columns - 1 {
                    ui.end_row();
                }
            }
        });
    chosen
}

/// One choice in a grid: its picture, its name under it, the chosen one in the accent.
fn tile(ui: &mut Ui, palette: &mut Palette, pick: &Pick, on: bool, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, width + 18.0), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, &pick.name));
    let hovered = response.hovered();
    if on || hovered {
        ui.painter().rect(
            rect,
            8,
            if on { ACCENT_FILL } else { RAISED },
            Stroke::new(1.0, if on { ACCENT } else { BORDER }),
            egui::StrokeKind::Inside,
        );
    }
    let image = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(width - 12.0, width - 12.0));
    picture(ui, palette, image, pick.choice);
    let mut job = egui::text::LayoutJob::simple(
        pick.name.clone(),
        FontId::proportional(11.5),
        if on {
            ACCENT_TEXT
        } else if hovered {
            TEXT
        } else {
            SOFT
        },
        rect.width() - 6.0,
    );
    job.wrap.max_rows = 1;
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(rect.center().x, image.bottom() + 3.0), galley, TEXT);
    response.on_hover_text(&pick.name).clicked()
}

/// How an area tool takes its blocks: a box, a brush stroke, or a lasso; and the brush's
/// size.
fn shape(ui: &mut Ui, session: &mut Session, cells: bool) {
    let state = &mut session.blocks;
    let options: &[(&str, bool, bool)] = if cells {
        &[("Stroke", true, false), ("Lasso", false, true)]
    } else {
        &[
            ("Box", false, false),
            ("Brush", true, false),
            ("Lasso", false, true),
        ]
    };
    section(ui, "Area   B");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for &(name, brush, lasso) in options {
            let on = state.lasso == lasso && (lasso || cells || state.brush == brush);
            if segment(ui, on, name) {
                state.brush = brush;
                state.lasso = lasso;
            }
        }
    });
    if cells && !state.lasso {
        let mut r = state.cell_radius;
        ui.add(egui::Slider::new(&mut r, 1..=16).text("cells"));
        state.cell_radius = r;
    } else if state.brush && !state.lasso {
        let mut r = state.radius;
        ui.add(egui::Slider::new(&mut r, 0..=8).text("blocks"));
        state.radius = r;
    }
}

/// A catalog entry's picture in `rect`: its icon, or for what has none, a sign of it.
fn entry_picture(ui: &Ui, palette: &mut Palette, rect: Rect, entry: &Entry) {
    let radius = (rect.width() * 0.12).clamp(3.0, 6.0) as u8;
    if let Some(texture) = entry
        .icon
        .as_deref()
        .and_then(|e| palette.icon(ui.ctx(), e))
    {
        egui::Image::from_texture((texture, rect.size()))
            .corner_radius(radius)
            .paint_at(ui, rect);
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, radius, RAISED);
    let big = FontId::proportional(rect.height() * 0.42);
    match &entry.placing {
        Placing::Start(n) => {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                n.to_string(),
                big,
                TEXT,
            );
        }
        Placing::Camp(tier) => {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                tier.name().to_uppercase(),
                FontId::proportional(rect.height() * 0.2),
                SOFT,
            );
        }
        Placing::Scenery(_) => icons::paint(
            painter,
            icons::square(rect.center(), rect.width() * 0.5),
            Icon::World,
            MUTED,
        ),
        Placing::Camera => icons::paint(
            painter,
            icons::square(rect.center(), rect.width() * 0.5),
            Icon::Camera,
            MUTED,
        ),
        _ => icons::paint(
            painter,
            icons::square(rect.center(), rect.width() * 0.5),
            Icon::Place,
            MUTED,
        ),
    }
}

/// One entry in a catalog grid: its picture, its name under it.
fn place_tile(ui: &mut Ui, palette: &mut Palette, entry: &Entry, on: bool, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, width + 26.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, &entry.name)
    });
    let hovered = response.hovered();
    if on || hovered {
        ui.painter().rect(
            rect,
            8,
            if on { ACCENT_FILL } else { RAISED },
            Stroke::new(1.0, if on { ACCENT } else { BORDER }),
            egui::StrokeKind::Inside,
        );
    }
    let image = Rect::from_min_size(rect.min + vec2(7.0, 6.0), vec2(width - 14.0, width - 14.0));
    entry_picture(ui, palette, image, entry);
    let mut job = egui::text::LayoutJob::simple(
        entry.name.clone(),
        FontId::proportional(11.0),
        if on {
            ACCENT_TEXT
        } else if hovered {
            TEXT
        } else {
            SOFT
        },
        rect.width() - 6.0,
    );
    job.wrap.max_rows = 2;
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    ui.painter()
        .galley(pos2(rect.center().x, image.bottom() + 3.0), galley, TEXT);
    response.on_hover_text(&entry.name).clicked()
}

/// A grid of entries; the one clicked.
fn place_grid(
    ui: &mut Ui,
    palette: &mut Palette,
    salt: impl std::hash::Hash + std::fmt::Debug,
    entries: &[&Entry],
    current: &Placing,
) -> Option<Placing> {
    let mut chosen = None;
    let columns = 3;
    let width = tile_width(ui, columns);
    egui::Grid::new(salt)
        .spacing(vec2(4.0, 4.0))
        .show(ui, |ui| {
            for (i, entry) in entries.iter().enumerate() {
                if place_tile(ui, palette, entry, &entry.placing == current, width) {
                    chosen = Some(entry.placing.clone());
                }
                if i % columns == columns - 1 {
                    ui.end_row();
                }
            }
        });
    chosen
}

/// What Place puts down from `section` of the catalog: a search over the section, its
/// categories and their groups, and a grid of what is in the group.
fn catalog(ui: &mut Ui, session: &mut Session, section: Section) {
    let state = &mut session.blocks;
    let current = state.placing.clone();
    let mut chosen = None;
    let (catalog, palette) = (&state.catalog, &mut state.palette);
    let categories: Vec<(usize, &super::catalog::Category)> = catalog
        .categories
        .iter()
        .enumerate()
        .filter(|(_, c)| c.section == section)
        .collect();
    if categories.is_empty() {
        note(ui, "Nothing to place yet");
        return;
    }
    let all = categories
        .iter()
        .map(|(_, c)| c.groups.len())
        .sum::<usize>();
    if all > 4 || categories.iter().any(|(_, c)| c.groups.len() > 1) {
        ui.add(
            egui::TextEdit::singleline(&mut state.place_search)
                .hint_text("Search…")
                .desired_width(f32::INFINITY),
        );
    }
    let search = state.place_search.trim().to_lowercase();
    if search.is_empty() {
        // Within the section: its category (Buildings, Units…), then the group.
        if !categories.iter().any(|(i, _)| *i == state.place_category) {
            state.place_category = categories[0].0;
            state.place_group = 0;
        }
        if categories.len() > 1 {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (i, category) in &categories {
                    if ui
                        .selectable_label(
                            state.place_category == *i,
                            RichText::new(&category.name).size(12.5),
                        )
                        .clicked()
                    {
                        state.place_category = *i;
                        state.place_group = 0;
                    }
                }
            });
        }
        let Some(category) = catalog.categories.get(state.place_category) else {
            return;
        };
        state.place_group = state
            .place_group
            .min(category.groups.len().saturating_sub(1));
        if category.groups.len() > 1 {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (i, group) in category.groups.iter().enumerate() {
                    if ui
                        .selectable_label(
                            state.place_group == i,
                            RichText::new(&group.name).size(11.5).color(MUTED),
                        )
                        .clicked()
                    {
                        state.place_group = i;
                    }
                }
            });
        }
        ui.add_space(6.0);
        if let Some(group) = category.groups.get(state.place_group) {
            let entries: Vec<&Entry> = group.entries.iter().collect();
            chosen = place_grid(
                ui,
                palette,
                ("place-grid", state.place_category, state.place_group),
                &entries,
                &current,
            );
        }
    } else {
        let mut any = false;
        for (_, category) in &categories {
            for group in &category.groups {
                let entries: Vec<&Entry> = group
                    .entries
                    .iter()
                    .filter(|e| e.name.to_lowercase().contains(&search))
                    .collect();
                if entries.is_empty() {
                    continue;
                }
                any = true;
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("{}  ›  {}", category.name, group.name))
                        .size(11.0)
                        .color(MUTED),
                );
                if let Some(p) = place_grid(
                    ui,
                    palette,
                    ("place-search", &category.name, &group.name),
                    &entries,
                    &current,
                ) {
                    chosen = Some(p);
                }
            }
        }
        if !any {
            note(ui, "Nothing matches");
        }
    }
    if let Some(placing) = chosen {
        let neutral = state.catalog.find(&placing).is_none_or(|e| e.neutral);
        if !neutral && state.owner == 0 {
            state.owner = 1;
        }
        state.placing = placing;
    }
}

/// How finely Place and moves snap what may stand anywhere: whole blocks or single
/// cells (X). Buildings, starts and nodes always keep the building lattice.
pub(super) fn precision(ui: &mut Ui, session: &mut Session) {
    let fine = &mut session.blocks.fine;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.label(RichText::new("Snap").size(11.5).color(MUTED));
        if segment(ui, !*fine, "4 cells") {
            *fine = false;
        }
        if segment(ui, *fine, "1 cell") {
            *fine = true;
        }
        ui.label(RichText::new("X").monospace().size(10.5).color(FAINT));
    });
}

/// The settings of the chosen subtool's tool, down the map panel.
pub(super) fn panel(
    ui: &mut Ui,
    session: &mut Session,
    sub: Sub,
    edits: &mut Vec<crate::tabs::Edit>,
) {
    let tool = session.blocks.tool;
    // A capture asks to see the kinds (they always show here).
    session.blocks.open_picker = false;
    heading(ui, sub.category().name(), sub.name());
    match sub {
        Sub::Levels => {
            section(ui, "Tool");
            if let Some(t) = tools_row(
                ui,
                tool,
                &[
                    (BlockTool::Raise, Icon::Raise, "Raise"),
                    (BlockTool::Level, Icon::Level, "Level"),
                ],
            ) {
                session.blocks.tool = t;
            }
            note(
                ui,
                match tool {
                    BlockTool::Level => {
                        "The area takes the level of the block the drag begins on.   W"
                    }
                    _ => "Drag over blocks to raise them a level; Shift lowers.   Z",
                },
            );
            shape(ui, session, false);
        }
        Sub::Edges => {
            section(ui, "Tool");
            if let Some(t) = tools_row(
                ui,
                tool,
                &[
                    (BlockTool::Ramp, Icon::Ramp, "Ramp"),
                    (BlockTool::Slope, Icon::Slope, "Slope"),
                    (BlockTool::Cut, Icon::Cut, "Cut"),
                    (BlockTool::Round, Icon::Round, "Round"),
                ],
            ) {
                session.blocks.tool = t;
            }
            match tool {
                BlockTool::Ramp => ramp(ui, session),
                BlockTool::Slope => slope(ui, session, edits),
                BlockTool::Cut => note(
                    ui,
                    "Click near a block's corner to cut it; again removes the cut.   T",
                ),
                _ => {
                    note(
                        ui,
                        "Drag over a plateau's edge to cut its corners at 45°; Shift uncuts.   O",
                    );
                    shape(ui, session, false);
                }
            }
        }
        Sub::Sculpt => sculpt_settings(ui, session),
        Sub::Kinds | Sub::Water => {
            let water = sub == Sub::Water;
            section(ui, "Lays");
            let cells = tool == BlockTool::Cells;
            if let Some(c) = tools_row(
                ui,
                cells,
                &[
                    (false, Icon::Paint, "Whole blocks"),
                    (true, Icon::Cells, "Cell by cell"),
                ],
            ) {
                session.blocks.tool = if c {
                    BlockTool::Cells
                } else {
                    BlockTool::Paint
                };
            }
            note(
                ui,
                if cells {
                    "Cell by cell, for shores and edges at any angle; Shift clears.   C"
                } else {
                    "Drag over blocks to make them the chosen kind.   Shift C"
                },
            );
            section(ui, "Kind");
            let state = &mut session.blocks;
            let current = if cells { state.cell_kind } else { state.kind };
            if let Some(Choice::Kind(kind)) = tiles(
                ui,
                &mut state.palette,
                if water { "water-kinds" } else { "land-kinds" },
                Choice::Kind(current),
                &kind_picks(water),
            ) {
                if cells {
                    state.cell_kind = kind;
                } else {
                    state.kind = kind;
                }
            }
            shape(ui, session, cells);
        }
        Sub::Soil => {
            let state = &mut session.blocks;
            section(ui, "Soil");
            if state.grounds.is_empty() {
                note(ui, "This biome paints no soils.");
            }
            let options: Vec<(u8, &str)> = state
                .grounds
                .iter()
                .map(|(v, n)| (*v, n.as_str()))
                .collect();
            if let Some(v) = segments(ui, state.ground, &options) {
                state.ground = v;
            }
            note(ui, "Shift paints the base.");
            shape(ui, session, true);
        }
        Sub::CliffFace => {
            let state = &mut session.blocks;
            section(ui, "Face");
            let options: Vec<(u8, &str)> =
                state.walls.iter().map(|(v, n)| (*v, n.as_str())).collect();
            if let Some(v) = segments(ui, state.wall, &options) {
                state.wall = v;
            }
            note(
                ui,
                "Paint the cells at a wall's top; Shift paints the biome's wall.",
            );
            shape(ui, session, true);
        }
        Sub::Grass => {
            let state = &mut session.blocks;
            section(ui, "Grass");
            if state.grasses.is_empty() {
                note(ui, "This biome grows no grass.");
            }
            let options: Vec<(u8, &str)> = state
                .grasses
                .iter()
                .map(|(v, n)| (*v, n.as_str()))
                .collect();
            if let Some(v) = segments(ui, state.grass, &options) {
                state.grass = v;
            }
            note(ui, "Shift clears the grass.");
            shape(ui, session, true);
        }
        Sub::Details => detail_settings(ui, session),
        Sub::Plants | Sub::Gameplay | Sub::Scenery | Sub::Cameras => {
            let section_of = sub.section().unwrap_or(Section::Gameplay);
            place_settings(ui, session, section_of);
        }
        Sub::Lights => {}
    }
}

/// Place's settings: how it snaps, whose it is, the amber, and the catalog's section.
fn place_settings(ui: &mut Ui, session: &mut Session, section_of: Section) {
    if section_of == Section::Cameras {
        note(
            ui,
            "Click where a saved camera should look; it looks from the south. Maps without a mission refuse them.",
        );
        cameras(ui, session);
        return;
    }
    precision(ui, session);
    let state = &session.blocks;
    let entry = state.catalog.find(&state.placing).cloned();
    match &state.placing {
        Placing::Definition(_) if entry.as_ref().is_some_and(|e| !e.neutral) => {
            let mut owner = session.blocks.owner;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                ui.label(RichText::new("Owner").size(11.5).color(MUTED));
                for n in 0..=8u8 {
                    let name = if n == 0 {
                        "none".to_string()
                    } else {
                        n.to_string()
                    };
                    if segment(ui, owner == n, &name) {
                        owner = n;
                    }
                }
            });
            session.blocks.owner = owner;
        }
        Placing::Amber => {
            ui.add(
                egui::Slider::new(&mut session.tools.amber, 500..=6000)
                    .step_by(100.0)
                    .text("amber"),
            );
        }
        Placing::Start(_) => note(ui, "Moves the start there when the map has it."),
        _ => {}
    }
    section(ui, "Places");
    catalog(ui, session, section_of);
}

/// The mission's saved cameras: a click selects one (Select shows its fields).
fn cameras(ui: &mut Ui, session: &mut Session) {
    let ids: Vec<String> = session
        .map
        .as_ref()
        .map(|m| super::cameras::of(m).iter().map(|c| c.id.clone()).collect())
        .unwrap_or_default();
    section(ui, "Saved cameras");
    if ids.is_empty() {
        note(ui, "None yet.");
    }
    for id in ids {
        if ui
            .selectable_label(false, RichText::new(&id).size(12.0))
            .on_hover_text("Select it to edit its view")
            .clicked()
        {
            let state = &mut session.blocks;
            state.tool = BlockTool::Select;
            state.selection = vec![(crate::map::tools::Picked::Camera, id)];
        }
    }
}

/// Ramp's stamp: its fall, width and length.
fn ramp(ui: &mut Ui, session: &mut Session) {
    let state = &mut session.blocks;
    section(ui, "Falls   R turns");
    // The compass as the map is drawn, north up, the middle empty.
    let compass = super::ramp::COMPASS;
    let place = |dir: u8| compass.iter().find(|(d, _, _)| *d == dir).map(|c| c.2);
    let rows: [[Option<u8>; 3]; 3] = [
        [dir_named("nw"), dir_named("n"), dir_named("ne")],
        [dir_named("w"), None, dir_named("e")],
        [dir_named("sw"), dir_named("s"), dir_named("se")],
    ];
    egui::Grid::new("ramp-compass")
        .spacing(vec2(3.0, 3.0))
        .show(ui, |ui| {
            for row in rows {
                for dir in row {
                    match dir.and_then(|d| place(d).map(|name| (d, name))) {
                        Some((d, name)) => {
                            if fall_button(ui, d, state.ramp.dir == d, name) {
                                state.ramp.dir = d;
                            }
                        }
                        None => {
                            ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                        }
                    }
                }
                ui.end_row();
            }
        });
    section(ui, "Size   [ ]");
    let most = super::ramp::MOST;
    ui.add(egui::Slider::new(&mut state.ramp.width, 1..=most).text("blocks wide"));
    ui.add(egui::Slider::new(&mut state.ramp.length, 1..=most).text("blocks long"));
    match &state.ramp_note {
        Some(why) => note(ui, why),
        None => note(ui, "click across a cliff · R turns · Shift removes"),
    }
}

/// The direction byte of a compass point (`n`, `ne`…).
fn dir_named(short: &str) -> Option<u8> {
    super::ramp::COMPASS
        .iter()
        .find(|(_, s, _)| *s == short)
        .map(|(d, _, _)| *d)
}

/// Slope's stroke: making a hill (brush or lasso, its width, which side gives way) or
/// removing one.
fn slope(ui: &mut Ui, session: &mut Session, edits: &mut Vec<crate::tabs::Edit>) {
    section(ui, "Hill");
    if let Some(remove) = segments(
        ui,
        session.blocks.slope_remove,
        &[(false, "Make hill"), (true, "Remove hill")],
    ) {
        session.blocks.slope_remove = remove;
    }
    if session.blocks.slope_remove {
        match &session.blocks.slope_note {
            Some(why) => note(ui, why),
            None => note(ui, "Click a hill to level it flat.   J"),
        }
        rebuild_hills(ui, session, edits);
        return;
    }
    section(ui, "Area");
    if let Some(lasso) = segments(
        ui,
        session.blocks.lasso,
        &[(false, "Brush"), (true, "Lasso")],
    ) {
        session.blocks.brush = true;
        session.blocks.lasso = lasso;
    }
    if !session.blocks.lasso {
        let mut r = session.blocks.radius;
        ui.add(egui::Slider::new(&mut r, 0..=8).text("blocks each side"));
        session.blocks.radius = r;
    }
    section(ui, "Gives way");
    let modes: Vec<(super::slope::SlopeMode, &str)> = super::slope::SlopeMode::ALL
        .iter()
        .map(|m| (*m, m.name()))
        .collect();
    if let Some(m) = segments(ui, session.blocks.slope, &modes) {
        session.blocks.slope = m;
    }
    match &session.blocks.slope_note {
        Some(why) => note(ui, why),
        None => note(ui, "Stroke across an edge; Shift-click levels a hill.   J"),
    }
    rebuild_hills(ui, session, edits);
}

/// Every hill of the map made again the way hills are made now (a map saved before a
/// change to them keeps its old heights until then).
fn rebuild_hills(ui: &mut Ui, session: &mut Session, edits: &mut Vec<crate::tabs::Edit>) {
    section(ui, "Whole map");
    if ui
        .button("Rebuild hills")
        .on_hover_text("Remakes every hill on this map.")
        .clicked()
    {
        edits.extend(super::rebuild_hills(session));
    }
}

/// Shape's brush (D122): what it does, its size in blocks, its strength and falloff, and
/// whether the view draws contours and where houses cannot stand.
fn sculpt_settings(ui: &mut Ui, session: &mut Session) {
    use super::sculpt::Brush;
    let state = &mut session.blocks;
    section(ui, "Brush   K");
    let brushes: Vec<(Brush, &str)> = Brush::ALL.iter().map(|b| (*b, b.name())).collect();
    if let Some(b) = segments(ui, state.sculpt.brush, &brushes) {
        state.sculpt.brush = b;
    }
    if state.sculpt.brush == Brush::Flatten {
        note(ui, "To the height where the stroke begins.");
    }
    section(ui, "Size   [ ]");
    ui.add(
        egui::Slider::new(&mut state.shape_radius, 0.5..=16.0)
            .step_by(0.5)
            .text("blocks"),
    );
    let s = &mut state.sculpt;
    if s.brush.amounts() {
        ui.add(
            egui::Slider::new(&mut s.amount, 10.0..=300.0)
                .step_by(10.0)
                .suffix(" cm")
                .text("strength"),
        );
    } else {
        ui.add(egui::Slider::new(&mut s.strength, 0.05..=1.0).text("strength"));
    }
    ui.add(egui::Slider::new(&mut s.falloff, 0.0..=1.0).text("falloff"));
    section(ui, "Show");
    if segment(ui, state.contours, "Contours") {
        state.contours = !state.contours;
    }
}

/// The Detail brush (D133): what it lays (a kind's pieces mixed, one piece, or nothing:
/// the eraser), how wide it is, how much of the ground it covers, and how the pieces'
/// size and turn vary.
fn detail_settings(ui: &mut Ui, session: &mut Session) {
    use super::detail::{Pick as Laid, SCATTER_FROM, WIDEST};
    let Some(scene) = super::detail::sets(session) else {
        note(ui, "This biome has no ground details.");
        return;
    };
    let dressed = matches!(
        session.blocks.view,
        super::View::Generated | super::View::Split
    );
    let sets = &scene.light.biome.details;
    let state = &mut session.blocks;
    if sets.len() > 1 {
        section(ui, "Set");
        let chosen = state.detail.set(sets).map(|s| s.id.clone());
        let options: Vec<(Option<&str>, &str)> = sets
            .iter()
            .map(|s| (Some(s.id.as_str()), s.name.as_str()))
            .collect();
        if let Some(Some(id)) = segments(ui, chosen.as_deref(), &options) {
            state.detail.set = id.to_string();
        }
    }
    let Some(set) = state.detail.set(sets) else {
        return;
    };
    let s = sets.iter().position(|x| x.id == set.id).unwrap_or(0) as u8;
    let first = |group: &str| {
        let at = set.pieces.iter().position(|p| p.group == group);
        Choice::Mix(s, at.unwrap_or(0) as u16)
    };
    let pick = |choice: Choice, name: &str| Pick {
        choice,
        name: name.replace('-', " "),
    };
    // The kind: the eraser, or one of the set's groups.
    section(ui, "Lays");
    let mut kinds = vec![pick(Choice::Eraser, "Eraser")];
    kinds.extend(set.groups().into_iter().map(|g| pick(first(g), g)));
    let group = state.detail.group(set).map(str::to_string);
    let current = group.as_deref().map_or(Choice::Eraser, first);
    if let Some(choice) = tiles(ui, &mut state.palette, "detail-kind", current, &kinds) {
        state.detail.pick = match choice {
            Choice::Mix(_, i) => Laid::Group(set.pieces[i as usize].group.clone()),
            _ => Laid::Eraser,
        };
    }
    // One of the kind's pieces, or all of them mixed.
    if let Some(group) = state.detail.group(set).map(str::to_string) {
        section(ui, "Piece");
        let mixed = first(&group);
        let mut pieces = vec![pick(mixed, "Mixed")];
        for (i, p) in set.pieces.iter().enumerate() {
            if p.group == group {
                pieces.push(pick(Choice::Piece(s, i as u16), &p.name));
            }
        }
        let current = match &state.detail.pick {
            Laid::Piece(name) => set
                .piece(name)
                .map_or(mixed, |(i, _)| Choice::Piece(s, i as u16)),
            _ => mixed,
        };
        if let Some(choice) = tiles(ui, &mut state.palette, "detail-piece", current, &pieces) {
            state.detail.pick = match choice {
                Choice::Piece(_, i) => Laid::Piece(set.pieces[i as usize].name.clone()),
                _ => Laid::Group(group),
            };
        }
    }
    section(ui, "Brush   [ ]");
    let brush = &mut state.detail;
    ui.add(
        egui::Slider::new(&mut brush.radius, 0.0..=WIDEST)
            .step_by(0.25)
            .suffix(" m")
            .text("radius"),
    );
    let scatters = brush.radius >= SCATTER_FROM;
    if brush.pick != Laid::Eraser {
        if scatters {
            ui.add(
                egui::Slider::new(&mut brush.density, 0.02..=0.8)
                    .step_by(0.02)
                    .text("density"),
            );
        }
        ui.add(
            egui::Slider::new(&mut brush.size, 0.4..=2.5)
                .step_by(0.05)
                .text("size"),
        );
        ui.add(
            egui::Slider::new(&mut brush.vary, 0.0..=1.0)
                .step_by(0.05)
                .text("vary"),
        );
        ui.add(
            egui::Slider::new(&mut brush.turn, 0.0..=180.0)
                .step_by(5.0)
                .suffix("°")
                .text("turn"),
        );
    }
    if !dressed {
        note(ui, "Details show in the Generated view.");
    } else if brush.pick == Laid::Eraser {
        note(ui, "Takes away what lies under it.");
    } else if scatters {
        note(ui, "Shift erases.");
    } else {
        note(ui, "Click lays one · drag turns it · Shift erases.");
    }
}

/// A key's chip beside the view switch's buttons.
fn key_chip(ui: &mut Ui, key: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(22.0, 30.0), Sense::hover());
    let chip = Rect::from_center_size(rect.center(), vec2(17.0, 17.0));
    ui.painter()
        .rect_stroke(chip, 4, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
    ui.painter().text(
        chip.center(),
        Align2::CENTER_CENTER,
        key,
        FontId::monospace(10.5),
        MUTED,
    );
}

/// The view switch, floating at the top of the view: the blocks, the world the biome
/// makes of them (G), or both side by side (V).
pub(super) fn view_bar(ctx: &egui::Context, session: &mut Session, view: Rect) {
    egui::Area::new(Id::new(("block-view", &session.root)))
        .order(Order::Foreground)
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(view.center_top() + vec2(0.0, 12.0))
        .constrain_to(view)
        .show(ctx, |ui| {
            frame()
                .inner_margin(egui::Margin::symmetric(5, 5))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
                    ui.horizontal(|ui| {
                        let views = [
                            (View::Blocks, Icon::Blocks, "Blocks", "The blocks themselves   G"),
                            (
                                View::Generated,
                                Icon::World,
                                "Generated",
                                "The world the biome makes of the blocks   G",
                            ),
                            (
                                View::Split,
                                Icon::Split,
                                "Split",
                                "The blocks and the generated world side by side, one camera; the world follows two seconds after the last edit   V",
                            ),
                        ];
                        for (shown, icon, name, hint) in views {
                            if shown == View::Split {
                                key_chip(ui, "G");
                            }
                            let on = session.blocks.view == shown;
                            if view_button(ui, icon, name, hint, on) && !on {
                                let next = match shown {
                                    View::Split => session.blocks.toggle(shown),
                                    other => other,
                                };
                                session.blocks.set_view(next);
                                session.stale = true;
                            }
                        }
                        key_chip(ui, "V");
                    });
                });
        });
}

/// One side of the view switch: its icon and name, highlighted when shown.
fn view_button(ui: &mut Ui, icon: Icon, name: &str, hint: &str, on: bool) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(name.to_string(), FontId::proportional(12.5), TEXT);
    let size = vec2(10.0 + 18.0 + 7.0 + galley.size().x + 12.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, name));

    let hovered = response.hovered();
    let painter = ui.painter();
    if on {
        painter.rect(
            rect,
            7,
            ACCENT_FILL,
            Stroke::new(1.0, ACCENT),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        painter.rect_filled(rect, 7, SELECTED);
    }
    let color = if on {
        ACCENT_TEXT
    } else if hovered {
        TEXT
    } else {
        MUTED
    };
    icons::paint(
        painter,
        icons::square(pos2(rect.left() + 10.0 + 9.0, rect.center().y), 18.0),
        icon,
        color,
    );
    painter.text(
        pos2(rect.left() + 10.0 + 18.0 + 7.0, rect.center().y),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.5),
        color,
    );
    response.on_hover_text(hint).clicked()
}
