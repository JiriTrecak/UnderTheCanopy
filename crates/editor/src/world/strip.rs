//! The chosen tool's settings in the map panel (D142): its brush, the kinds it lays
//! down, what Place puts down, each laid out down the panel under the toolbar's
//! subtool; and the view switch floating at the top of the view (the blocks, the
//! generated world, both side by side). The brush's settings come first; kinds, soils,
//! faces, grass, pieces and what Place puts down are galleries of their pictures
//! (`gallery`), a set or category a dropdown above its gallery.

use super::catalog::{Entry, Section};
use super::gallery;
use super::palette::{Choice, Palette};
use super::toolbar::Sub;
use super::{BlockTool, Placing, mesh, presets};
use crate::icons::{self, Icon};
use crate::map::Session;
use crate::previews;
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

/// A segment of a choice.
pub(super) fn segment(ui: &mut Ui, on: bool, text: &str) -> bool {
    ui.selectable_label(on, RichText::new(text).size(12.0))
        .clicked()
}

/// A row of segments, wrapping; the one clicked.
pub(super) fn segments<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: T,
    options: &[(T, &str)],
) -> Option<T> {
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
pub(super) fn section(ui: &mut Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(crate::widgets::eyebrow(title));
    ui.add_space(4.0);
}

pub(super) fn note(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).size(11.5).color(MUTED));
}

/// A slider of a share 0–1 shown in percent, labelled `label`, with `hint` on hover.
pub(super) fn percent(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    label: &str,
    hint: &str,
) -> egui::Response {
    ui.add(
        egui::Slider::new(value, range)
            .step_by(0.01)
            .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
            .custom_parser(|s| {
                s.trim()
                    .trim_end_matches('%')
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .map(|v| v / 100.0)
            })
            .text(label),
    )
    .on_hover_text(hint)
}

/// A brush's size slider in metres, labelled Size, `[ ]` on hover.
pub(super) fn size(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, step: f64) {
    ui.add(
        egui::Slider::new(value, range)
            .step_by(step)
            .suffix(" m")
            .text("Size"),
    )
    .on_hover_text("The brush's radius   [ ]");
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

/// `choice`'s picture in `rect`: its generated preview, its texture or portrait, else its
/// colour in the block view (water, or a biome without the texture).
pub(super) fn picture(ui: &Ui, palette: &mut Palette, rect: Rect, choice: Choice) {
    let radius = gallery::corner(rect);
    if let Choice::Kind(kind) = choice
        && gallery::image(
            ui,
            rect,
            palette.preview(ui.ctx(), &previews::kind(kind.name())),
        )
    {
        return;
    }
    // A ground detail lies on the biome's ground.
    if matches!(choice, Choice::Piece(..) | Choice::Mix(..)) {
        picture(ui, palette, rect, Choice::Kind(BlockKind::Ground));
    }
    if gallery::image(ui, rect, palette.texture(ui.ctx(), choice)) {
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
}

/// A gallery of choices with their pictures and names; the one clicked.
fn tiles(
    ui: &mut Ui,
    palette: &mut Palette,
    salt: &str,
    current: Choice,
    picks: &[Pick],
) -> Option<Choice> {
    gallery::grid(ui, ("tool-tiles", salt), picks, |ui, pick, width| {
        gallery::tile(
            ui,
            width,
            &pick.name,
            None,
            None,
            pick.choice == current,
            true,
            |ui, r| picture(ui, palette, r, pick.choice),
        )
        .clicked()
    })
    .map(|i| picks[i].choice)
}

/// A gallery of a biome's layers (soils, wall faces, grass kinds: value, name and its
/// preview's key), each its generated preview or `fallback`'s picture; the value clicked.
fn layers(
    ui: &mut Ui,
    palette: &mut Palette,
    salt: &str,
    current: u8,
    items: &[(u8, String, String)],
    icon: Icon,
    mut fallback: impl FnMut(&Ui, &mut Palette, Rect, usize) -> bool,
) -> Option<u8> {
    let indexed: Vec<(usize, &(u8, String, String))> = items.iter().enumerate().collect();
    gallery::grid(ui, salt, &indexed, |ui, (i, (value, name, key)), width| {
        gallery::tile(
            ui,
            width,
            name,
            None,
            None,
            *value == current,
            true,
            |ui, r| {
                if !gallery::image(ui, r, palette.preview(ui.ctx(), key))
                    && !fallback(ui, palette, r, *i)
                {
                    gallery::sign(ui, r, icon);
                }
            },
        )
        .clicked()
    })
    .map(|i| items[i].0)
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
        ui.add(
            egui::Slider::new(&mut r, 1..=16)
                .suffix(" cells")
                .text("Size"),
        )
        .on_hover_text("The brush's radius   [ ]");
        state.cell_radius = r;
    } else if state.brush && !state.lasso {
        let mut r = state.radius;
        ui.add(egui::Slider::new(&mut r, 0..=32).suffix(" m").text("Size"))
            .on_hover_text("The brush's radius; 0 takes the blocks the stroke crosses   [ ]");
        state.radius = r;
    }
}

/// A catalog entry's picture in `rect`: its generated preview, its icon (a camp's leader
/// with its followers), or for what has none, a sign of it.
fn entry_picture(ui: &Ui, palette: &mut Palette, rect: Rect, entry: &Entry) {
    if entry
        .preview
        .as_deref()
        .is_some_and(|key| gallery::image(ui, rect, palette.preview(ui.ctx(), key)))
    {
        return;
    }
    let icon = entry
        .icon
        .as_deref()
        .and_then(|e| palette.icon(ui.ctx(), e));
    if let Some((with, n)) = &entry.with {
        camp_picture(ui, palette, rect, icon, with, *n);
        return;
    }
    if gallery::image(ui, rect, icon) {
        return;
    }
    let sign = match &entry.placing {
        Placing::Scenery(_) => Icon::World,
        Placing::Camera => Icon::Camera,
        _ => Icon::Place,
    };
    gallery::sign(ui, rect, sign);
}

/// A camp's picture: its leader's portrait, its followers' in the lower right corner with
/// how many of them there are.
fn camp_picture(
    ui: &Ui,
    palette: &mut Palette,
    rect: Rect,
    leader: Option<egui::TextureId>,
    with: &str,
    n: u8,
) {
    if !gallery::image(ui, rect, leader) {
        gallery::sign(ui, rect, Icon::Units);
    }
    let side = (rect.width() * 0.44).round();
    let small = Rect::from_min_size(rect.max - vec2(side + 3.0, side + 3.0), vec2(side, side));
    ui.painter()
        .rect_filled(small.expand(2.0), gallery::corner(small) + 1, PANEL);
    if !gallery::image(ui, small, palette.icon(ui.ctx(), with)) {
        gallery::sign(ui, small, Icon::Units);
    }
    let text = format!("×{n}");
    let font = FontId::proportional(10.0);
    let galley = ui.painter().layout_no_wrap(text, font, Color32::WHITE);
    let chip = Rect::from_min_size(
        pos2(small.left() - 4.0, small.bottom() - 14.0),
        vec2(galley.size().x + 8.0, 14.0),
    );
    ui.painter()
        .rect_filled(chip, 4, Color32::from_black_alpha(210));
    ui.painter().galley(
        pos2(chip.left() + 4.0, chip.center().y - galley.size().y / 2.0),
        galley,
        Color32::WHITE,
    );
}

/// Player `n`'s colour (from 1) on the map, for a main base's tag.
fn player_color(session: &Session, n: u8) -> Option<Color32> {
    let c = session
        .scene
        .as_ref()?
        .colors
        .get(usize::from(n).checked_sub(1)?)?;
    Some(egui::Rgba::from_rgb(c[0], c[1], c[2]).into())
}

/// A gallery of entries; the one clicked.
fn place_grid(
    ui: &mut Ui,
    palette: &mut Palette,
    salt: impl std::hash::Hash + std::fmt::Debug,
    entries: &[&Entry],
    current: &Placing,
    colors: &[Option<Color32>],
) -> Option<Placing> {
    gallery::grid(ui, salt, entries, |ui, entry, width| {
        let tag = match (&entry.placing, &entry.tag) {
            (Placing::MainBase(n), Some(tag)) => Some(gallery::Tag {
                color: colors
                    .get(usize::from(*n).saturating_sub(1))
                    .copied()
                    .flatten()
                    .unwrap_or(tag.color),
                ..tag.clone()
            }),
            (_, tag) => tag.clone(),
        };
        gallery::tile(
            ui,
            width,
            &entry.name,
            entry.hover.as_deref(),
            tag.as_ref(),
            &entry.placing == current,
            true,
            |ui, r| entry_picture(ui, palette, r, entry),
        )
        .clicked()
    })
    .map(|i| entries[i].placing.clone())
}

/// What Place puts down from `section` of the catalog: a search over the section, its
/// category and group in dropdowns, and a gallery of what is in the group.
fn catalog(ui: &mut Ui, session: &mut Session, section: Section) {
    let most = canopy_content::placement::MAX_PLAYERS;
    let colors: Vec<Option<Color32>> = (1..=most).map(|n| player_color(session, n)).collect();
    // Main bases P1–P8, and one player past the highest the map has (up to 32).
    let bases = session.map.as_ref().map_or(8, |m| {
        let top = m.player_starts.iter().map(|s| s.player);
        let top = top.chain(m.bases.iter().filter_map(|b| b.player)).max();
        top.unwrap_or(0).saturating_add(1).clamp(8, most)
    });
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
            let options: Vec<(usize, String)> = categories
                .iter()
                .map(|(i, c)| (*i, c.name.clone()))
                .collect();
            if let Some(c) = gallery::dropdown(ui, "Category", &state.place_category, &options) {
                state.place_category = c;
                state.place_group = 0;
            }
        }
        let Some(category) = catalog.categories.get(state.place_category) else {
            return;
        };
        state.place_group = state
            .place_group
            .min(category.groups.len().saturating_sub(1));
        if category.groups.len() > 1 {
            ui.add_space(2.0);
            let options: Vec<(usize, String)> = category
                .groups
                .iter()
                .enumerate()
                .map(|(i, g)| (i, g.name.clone()))
                .collect();
            if let Some(g) = gallery::dropdown(ui, "Group", &state.place_group, &options) {
                state.place_group = g;
            }
        }
        ui.add_space(6.0);
        if let Some(group) = category.groups.get(state.place_group) {
            let entries: Vec<&Entry> = group
                .entries
                .iter()
                .filter(|e| !matches!(e.placing, Placing::MainBase(n) if n > bases))
                .collect();
            chosen = place_grid(
                ui,
                palette,
                ("place-grid", state.place_category, state.place_group),
                &entries,
                &current,
                &colors,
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
                    &colors,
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

/// How Place and moves snap scenery and cameras: whole metres, or free (X). Units and camps
/// keep cell centres; buildings, starts and nodes the building lattice.
pub(super) fn precision(ui: &mut Ui, session: &mut Session) {
    let free = &mut session.blocks.free;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.label(RichText::new("Snap").size(11.5).color(MUTED));
        if segment(ui, !*free, "1 m") {
            *free = false;
        }
        if segment(ui, *free, "Free") {
            *free = true;
        }
        ui.label(RichText::new("X").monospace().size(10.5).color(FAINT));
    });
}

/// The settings of the chosen subtool's tool, down the map panel.
pub(super) fn panel(ui: &mut Ui, session: &mut Session, sub: Sub) {
    let tool = session.blocks.tool;
    // A capture asks to see the kinds (they always show here).
    session.blocks.open_picker = false;
    heading(
        ui,
        session.blocks.category.over(session.blocks.mode),
        sub.name(),
    );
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
        Sub::Ramps => ramp(ui, session),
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
                BlockTool::Slope => slope(ui, session),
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
                    "Brush the kind cell by cell, levels kept; Shift lays ground.   C"
                } else {
                    "Drag over blocks to make them the chosen kind.   Shift C"
                },
            );
            shape(ui, session, cells);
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
        }
        Sub::Soil => {
            let state = &mut session.blocks;
            section(ui, "Brush   [ ]");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (name, lasso) in [("Brush", false), ("Lasso", true)] {
                    if segment(ui, state.lasso == lasso, name) {
                        state.lasso = lasso;
                        state.brush = !lasso;
                    }
                }
            });
            if !state.lasso {
                size(ui, &mut state.paint_radius, 0.5..=24.0, 0.5);
            }
            presets::row(ui, state, presets::Brush::Ground);
            let lit = presets::held(state, presets::Brush::Ground).is_none();
            let lasso = state.lasso;
            presets::custom(ui, lit, presets::Brush::Ground, |ui| {
                percent(
                    ui,
                    &mut state.paint_strength,
                    0.05..=1.0,
                    "Strength",
                    "How much of the soil one pass lays",
                );
                if !lasso {
                    percent(
                        ui,
                        &mut state.paint_falloff,
                        0.0..=1.0,
                        "Falloff",
                        "How much of the radius fades out",
                    );
                }
                percent(
                    ui,
                    &mut state.paint_noise,
                    0.0..=1.0,
                    "Noise",
                    "Breaks the paint into flecks",
                );
            });
            section(ui, "Soil");
            if state.grounds.is_empty() {
                note(ui, "This biome paints no soils.");
            }
            let items: Vec<(u8, String, String)> = state
                .grounds
                .iter()
                .map(|(v, n, texture)| (*v, n.clone(), previews::soil(texture)))
                .collect();
            let textures: Vec<String> = state.grounds.iter().map(|g| g.2.clone()).collect();
            if let Some(v) = layers(
                ui,
                &mut state.palette,
                "soils",
                state.ground,
                &items,
                Icon::Ground,
                |ui, palette, r, i| gallery::image(ui, r, palette.ground(ui.ctx(), &textures[i])),
            ) {
                state.ground = v;
            }
            note(ui, "Shift paints the base.");
            if ui
                .button("Ground textures…")
                .on_hover_text("The biome's layers: their textures, scale and tint")
                .clicked()
            {
                session.blocks.open_ground = true;
            }
        }
        Sub::CliffFace => {
            shape(ui, session, true);
            let state = &mut session.blocks;
            section(ui, "Face");
            let items: Vec<(u8, String, String)> = state
                .walls
                .iter()
                .map(|(v, n)| (*v, n.clone(), previews::wall(n)))
                .collect();
            if let Some(v) = layers(
                ui,
                &mut state.palette,
                "faces",
                state.wall,
                &items,
                Icon::Wall,
                |_, _, _, _| false,
            ) {
                state.wall = v;
            }
            note(
                ui,
                "Paint the cells at a wall's top; Shift paints the biome's wall.",
            );
        }
        Sub::Grass => {
            shape(ui, session, true);
            let state = &mut session.blocks;
            section(ui, "Grass");
            if state.grasses.is_empty() {
                note(ui, "This biome grows no grass.");
            }
            let items: Vec<(u8, String, String)> = state
                .grasses
                .iter()
                .map(|(v, n)| (*v, n.clone(), previews::grass(n)))
                .collect();
            if let Some(v) = layers(
                ui,
                &mut state.palette,
                "grasses",
                state.grass,
                &items,
                Icon::Grass,
                |_, _, _, _| false,
            ) {
                state.grass = v;
            }
            note(ui, "Shift clears the grass.");
        }
        Sub::Details => detail_settings(ui, session),
        Sub::Scatter => scatter_settings(ui, session),
        // Its panel makes edits (`super::patch::panel`, from the map panel).
        Sub::Patch | Sub::Outlines | Sub::Rivers | Sub::Hills => {}
        Sub::Plants | Sub::Gameplay | Sub::Places | Sub::Scenery | Sub::Cameras => {
            let section_of = sub.section().unwrap_or(Section::Gameplay);
            place_settings(ui, session, section_of);
        }
        Sub::Lights => {}
    }
}

/// Place's settings: how it snaps, whose it is, a base's turn and fruit, and the catalog's
/// section.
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
        Placing::MainBase(_) | Placing::Expansion => {
            if matches!(state.placing, Placing::MainBase(_)) {
                note(ui, "Moves the main base there when the map has it.");
            }
            super::bases::place_settings(ui, session);
        }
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

/// Ramp's ramp (D160): its size, how far it cuts into the plateau, its edges.
fn ramp(ui: &mut Ui, session: &mut Session) {
    let state = &mut session.blocks;
    section(ui, "Size   [ ]");
    let (least, most) = (
        canopy_content::map::ramp::LEAST,
        canopy_content::map::ramp::MOST,
    );
    let stamp = &mut state.ramp;
    ui.add(
        egui::Slider::new(&mut stamp.width, least..=most)
            .step_by(2.0)
            .text("cells wide"),
    );
    ui.add(egui::Slider::new(&mut stamp.length, least..=most).text("cells long"));
    let length = stamp.length;
    ui.add(egui::Slider::new(&mut stamp.cut, 0..=length).text("cells cut in"));
    stamp.cut = stamp.cut.min(stamp.length);
    section(ui, "Edges   R");
    if let Some(edges) = edges_choice(ui, stamp.edges) {
        stamp.edges = edges;
    }
    match &state.ramp_note {
        Some(why) => note(ui, why),
        None => note(ui, "Click near a cliff edge · Shift removes"),
    }
}

/// Straight or natural edges, each a chip with a ramp seen from above; the one clicked.
pub(super) fn edges_choice(
    ui: &mut Ui,
    current: canopy_content::map::ramp::Edges,
) -> Option<canopy_content::map::ramp::Edges> {
    use canopy_content::map::ramp::Edges;
    let mut chosen = None;
    let width = ((ui.available_width() - 4.0) / 2.0).floor().min(120.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (edges, name, hint) in [
            (Edges::Straight, "Straight", "Straight sides, a crisp cut"),
            (
                Edges::Natural,
                "Natural",
                "A hill: sand spilling past its middle",
            ),
        ] {
            let on = current == edges;
            let (rect, response) = ui.allocate_exact_size(vec2(width, 58.0), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, name)
            });
            let (fill, stroke) = if on {
                (ACCENT_FILL, ACCENT)
            } else if response.hovered() {
                (SELECTED, CONTROL)
            } else {
                (RAISED, BORDER)
            };
            let painter = ui.painter();
            painter.rect(
                rect,
                6,
                fill,
                Stroke::new(1.0, stroke),
                egui::StrokeKind::Inside,
            );
            let art = Rect::from_min_max(
                rect.min + vec2(8.0, 6.0),
                pos2(rect.max.x - 8.0, rect.min.y + 38.0),
            );
            ramp_picture(
                painter,
                art,
                edges == Edges::Natural,
                if on { ACCENT_TEXT } else { SOFT },
            );
            painter.text(
                pos2(rect.center().x, rect.max.y - 10.0),
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(11.0),
                if on { ACCENT_TEXT } else { SOFT },
            );
            if response.on_hover_text(hint).clicked() {
                chosen = Some(edges);
            }
        }
    });
    chosen.filter(|c| *c != current)
}

/// A ramp seen from above in `rect`: the plateau's edge across the top, the ramp falling
/// from it, straight-sided or (`natural`) flaring into a hill's rounded foot.
fn ramp_picture(painter: &egui::Painter, rect: Rect, natural: bool, ink: Color32) {
    let edge = rect.min.y + rect.height() * 0.3;
    // The plateau.
    painter.rect_filled(
        Rect::from_min_max(rect.min, pos2(rect.max.x, edge)),
        2,
        ink.gamma_multiply(0.18),
    );
    painter.line_segment(
        [pos2(rect.min.x, edge), pos2(rect.max.x, edge)],
        Stroke::new(1.5, ink.gamma_multiply(0.7)),
    );
    let (cx, half) = (rect.center().x, rect.width() * 0.18);
    let bottom = rect.max.y;
    let outline: Vec<egui::Pos2> = if natural {
        // Sides that bow out into a wide, rounded foot.
        let n = 12;
        let side = |k: usize, sign: f32| {
            let t = k as f32 / n as f32;
            let flare = half + rect.width() * 0.22 * t * t;
            pos2(cx + sign * flare, edge + (bottom - edge) * t)
        };
        let mut points: Vec<egui::Pos2> = (0..=n).map(|k| side(k, -1.0)).collect();
        points.extend((0..=n).rev().map(|k| side(k, 1.0)));
        points
    } else {
        vec![
            pos2(cx - half, edge),
            pos2(cx - half, bottom),
            pos2(cx + half, bottom),
            pos2(cx + half, edge),
        ]
    };
    // Filled as a strip between its two sides (a hill's sides bow inwards).
    let mut mesh = egui::Mesh::default();
    let n = outline.len();
    let fill = ink.gamma_multiply(0.3);
    for k in 0..n / 2 {
        let (l0, r0) = (outline[k], outline[n - 1 - k]);
        mesh.colored_vertex(l0, fill);
        mesh.colored_vertex(r0, fill);
        if k > 0 {
            let i = (2 * k) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i + 1, i);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    let mut line = outline;
    if let Some(first) = line.first().copied() {
        line.push(first);
    }
    painter.add(egui::Shape::line(line, Stroke::new(1.2, ink)));
    // Its fall, downhill.
    let (a, b) = (pos2(cx, edge + 5.0), pos2(cx, bottom - 4.0));
    painter.line_segment([a, b], Stroke::new(1.2, ink));
    painter.line_segment([b, b + vec2(-3.0, -4.0)], Stroke::new(1.2, ink));
    painter.line_segment([b, b + vec2(3.0, -4.0)], Stroke::new(1.2, ink));
}

/// Slope: old hills cleared, whole (D157). New hills are ramps with natural edges (D160).
fn slope(ui: &mut Ui, session: &mut Session) {
    section(ui, "Old hills");
    match &session.blocks.slope_note {
        Some(why) => note(ui, why),
        None => note(ui, "Click a hill to level it flat.   J"),
    }
    note(ui, "New hills: Ramp, natural edges.");
}

/// Shape's brush (D122): what it does, its size in metres, its strength and falloff, and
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
    size(ui, &mut state.shape_radius, 2.0..=64.0, 1.0);
    presets::row(ui, state, presets::Brush::Sculpt);
    let lit = presets::held(state, presets::Brush::Sculpt).is_none();
    presets::custom(ui, lit, presets::Brush::Sculpt, |ui| {
        let s = &mut state.sculpt;
        if s.brush.amounts() {
            ui.add(
                egui::Slider::new(&mut s.amount, 10.0..=300.0)
                    .step_by(10.0)
                    .suffix(" cm")
                    .text("Strength"),
            )
            .on_hover_text("How far one stroke moves the ground at its middle");
        } else {
            percent(
                ui,
                &mut s.strength,
                0.05..=1.0,
                "Strength",
                "How far towards its target one stroke goes",
            );
        }
        percent(
            ui,
            &mut s.falloff,
            0.0..=1.0,
            "Falloff",
            "How much of the radius fades out",
        );
    });
    section(ui, "Show");
    if ui
        .selectable_label(state.contours, RichText::new("Contours").size(12.0))
        .on_hover_text("Half-metre contours, and red where a house cannot stand")
        .clicked()
    {
        state.contours = !state.contours;
    }
}

/// The Detail brush (D133): its brush first (how wide it is, how much of the ground it
/// covers, how the pieces' size and turn vary), then what it lays: the set and the kind
/// (a group of the set's pieces, or the eraser) in dropdowns, and a gallery of the kind's
/// pieces, mixed or one by one.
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
    section(ui, "Brush   [ ]");
    size(ui, &mut state.detail.radius, 0.0..=WIDEST, 0.25);
    let scatters = state.detail.radius >= SCATTER_FROM;
    if state.detail.pick != Laid::Eraser {
        if scatters {
            presets::row(ui, state, presets::Brush::Detail);
        }
        let lit = presets::held(state, presets::Brush::Detail).is_none();
        let brush = &mut state.detail;
        presets::custom(ui, lit, presets::Brush::Detail, |ui| {
            if scatters {
                percent(
                    ui,
                    &mut brush.density,
                    0.02..=0.8,
                    "Density",
                    "How much of the ground the pieces cover",
                );
            }
            ui.add(
                egui::Slider::new(&mut brush.size, 0.4..=2.5)
                    .step_by(0.05)
                    .suffix("×")
                    .text("Piece size"),
            )
            .on_hover_text("The pieces' size against their own");
            percent(
                ui,
                &mut brush.vary,
                0.0..=1.0,
                "Vary",
                "How much of each piece's range of sizes is used",
            );
            ui.add(
                egui::Slider::new(&mut brush.turn, 0.0..=180.0)
                    .step_by(5.0)
                    .suffix("°")
                    .text("Turn"),
            )
            .on_hover_text("How far a piece turns from the stroke; 180° is any way");
        });
    }
    let brush = &state.detail;
    if !dressed {
        note(ui, "Details show in the Generated view.");
    } else if brush.pick == Laid::Eraser {
        note(ui, "Takes away what lies under it.");
    } else if scatters {
        note(ui, "Shift erases.");
    } else {
        note(ui, "Click lays one · drag turns it · Shift erases.");
    }
    section(ui, "Lays");
    if sets.len() > 1 {
        let chosen = state.detail.set(sets).map(|s| s.id.clone());
        let items: Vec<(Option<String>, String, Option<String>)> = sets
            .iter()
            .map(|s| (Some(s.id.clone()), s.name.clone(), None))
            .collect();
        let palette = &mut state.palette;
        // A set's picture: its first kind's pieces.
        let shown = gallery::picture_dropdown(ui, "Set", &chosen, &items, |ui, r, id| {
            let at = sets.iter().position(|x| Some(&x.id) == id.as_ref());
            match at {
                Some(i) => picture(ui, palette, r, Choice::Mix(i as u8, 0)),
                None => gallery::sign(ui, r, Icon::Detail),
            }
        });
        if let Some(Some(id)) = shown {
            state.detail.set = id;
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
    // The kind: the eraser, or one of the set's groups, each with its pieces' picture.
    let mut kinds: Vec<(Option<String>, String, Option<String>)> = vec![(
        None,
        "Eraser".into(),
        Some("Takes away what lies under it".into()),
    )];
    kinds.extend(
        set.groups()
            .into_iter()
            .map(|g| (Some(g.to_string()), g.replace('-', " "), None)),
    );
    let group = state.detail.group(set).map(str::to_string);
    let palette = &mut state.palette;
    let shown = gallery::picture_dropdown(ui, "Kind", &group, &kinds, |ui, r, kind| {
        let choice = match kind {
            Some(g) => first(g),
            None => Choice::Eraser,
        };
        picture(ui, palette, r, choice);
    });
    if let Some(kind) = shown {
        state.detail.pick = match kind {
            Some(g) => Laid::Group(g),
            None => Laid::Eraser,
        };
    }
    // One of the kind's pieces, or all of them mixed.
    if let Some(group) = state.detail.group(set).map(str::to_string) {
        ui.add_space(6.0);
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
    } else {
        ui.add_space(6.0);
        let eraser = [pick(Choice::Eraser, "Eraser")];
        tiles(
            ui,
            &mut state.palette,
            "detail-eraser",
            Choice::Eraser,
            &eraser,
        );
    }
}

/// The Scatter brush (D164): its brush first (size, density, scale, and where it lays:
/// anywhere, along a rim, a cliff's foot or a bank; a water set on water), then the set
/// it lays in a dropdown of their pictures, and a gallery of the set's pieces.
fn scatter_settings(ui: &mut Ui, session: &mut Session) {
    use super::scatter::{Mode, REACH_MOST, WIDEST};
    let dressed = matches!(
        session.blocks.view,
        super::View::Generated | super::View::Split
    );
    let state = &mut session.blocks;
    let brush = &mut state.scatter;
    if brush.sets.is_empty() {
        note(ui, "No scatter sets: add one in landscape/scatter.");
        return;
    }
    let Some(set) = brush
        .sets
        .iter()
        .find(|s| s.id == brush.set)
        .or(brush.sets.first())
        .cloned()
    else {
        return;
    };
    section(ui, "Brush   [ ]");
    size(ui, &mut brush.radius, 1.0..=WIDEST, 0.5);
    presets::row(ui, state, presets::Brush::Scatter);
    let lit = presets::held(state, presets::Brush::Scatter).is_none();
    let brush = &mut state.scatter;
    presets::custom(ui, lit, presets::Brush::Scatter, |ui| {
        percent(
            ui,
            &mut brush.density,
            0.02..=1.0,
            "Density",
            "How much of the ground the pieces' footprints cover",
        );
        let mut scale = brush.scale.unwrap_or([0.7, 1.3]);
        let before = scale;
        ui.add(
            egui::Slider::new(&mut scale[0], 0.2..=3.0)
                .step_by(0.05)
                .suffix("×")
                .text("Smallest"),
        )
        .on_hover_text("The smallest scale a piece is laid at");
        ui.add(
            egui::Slider::new(&mut scale[1], 0.2..=3.0)
                .step_by(0.05)
                .suffix("×")
                .text("Largest"),
        )
        .on_hover_text("The largest scale a piece is laid at");
        if scale != before {
            scale[1] = scale[1].max(scale[0]);
            brush.scale = Some(scale);
        }
        if brush.scale.is_some() && segment(ui, false, "Set's own scale") {
            brush.scale = None;
        }
    });
    section(ui, "Lays on");
    let modes: Vec<(Mode, &str)> = Mode::ALL.iter().map(|m| (*m, m.name())).collect();
    if let Some(mode) = segments(ui, brush.mode, &modes) {
        brush.mode = mode;
    }
    if brush.mode.edge() {
        ui.add(
            egui::Slider::new(&mut brush.reach, 1.0..=REACH_MOST)
                .step_by(1.0)
                .suffix(" cells")
                .text("From the edge"),
        )
        .on_hover_text("How far from the edge it lays");
    }
    if let Some(said) = &brush.note {
        note(ui, said);
    }
    if !dressed {
        note(ui, "Scenery shows in the Generated view.");
    }
    note(ui, "Drag to lay · Shift takes the set's pieces away.   U");
    section(ui, "Set");
    let items: Vec<(String, String, Option<String>)> = brush
        .sets
        .iter()
        .map(|s| (s.id.clone(), s.name.clone(), Some(s.pieces.join(", "))))
        .collect();
    let palette = &mut state.palette;
    if let Some(id) = gallery::picture_dropdown(ui, "Scatter set", &set.id, &items, |ui, r, id| {
        if !gallery::image(ui, r, palette.preview(ui.ctx(), &previews::scatter(id))) {
            gallery::sign(ui, r, Icon::Scatter);
        }
    }) {
        state.scatter.set = id;
    }
    ui.add_space(6.0);
    let pieces: Vec<(&String, &(String, f64))> = set.pieces.iter().zip(&set.scenery).collect();
    let palette = &mut state.palette;
    gallery::grid(
        ui,
        ("scatter-pieces", &set.id),
        &pieces,
        |ui, (name, (id, weight)), w| {
            let tag = (*weight != 1.0).then(|| gallery::Tag::new(format!("×{weight}"), MUTED));
            gallery::tile(ui, w, name, None, tag.as_ref(), false, false, |ui, r| {
                if !gallery::image(ui, r, palette.preview(ui.ctx(), &previews::scenery(id))) {
                    gallery::sign(ui, r, Icon::World);
                }
            });
            false
        },
    );
}

/// A key's chip beside the view switch's buttons.
fn key_chip(ui: &mut Ui, key: &str) {
    let wide = 17.0f32.max(key.chars().count() as f32 * 6.5 + 5.0);
    let (rect, _) = ui.allocate_exact_size(vec2(wide + 5.0, 30.0), Sense::hover());
    let chip = Rect::from_center_size(rect.center(), vec2(wide, 17.0));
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

/// The bar floating at the top of the view: the modes (Layout, Terrain, Detail), each
/// showing its own view; then Layout's readouts, Keep detail, mirror and Fit, or
/// Terrain's Keep detail (Detail shows the detailed world already).
pub(super) fn view_bar(ctx: &egui::Context, session: &mut Session, view: Rect) {
    use super::toolbar::{self, Mode};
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
                        for mode in Mode::ALL {
                            let on = session.blocks.mode == mode;
                            if view_button(ui, mode.icon(), mode.name(), mode.hint(), on) && !on {
                                toolbar::enter_mode(&mut session.blocks, mode);
                                if std::mem::take(&mut session.blocks.restage) {
                                    session.stale = true;
                                }
                            }
                        }
                        match session.blocks.mode {
                            Mode::Layout => {
                                divider(ui);
                                super::layout::bar(ui, session);
                            }
                            Mode::Terrain => {
                                divider(ui);
                                keep_detail(ui, session);
                            }
                            Mode::Detail => {}
                        }
                    });
                });
        });
}

/// Keep detail (V): a checkbox keeping the detailed (generated) world beside Layout's
/// and Terrain's own view. Whether it was switched.
pub(super) fn keep_detail(ui: &mut Ui, session: &mut Session) -> bool {
    let mut on = session.blocks.keep_detail;
    let response = ui
        .add(egui::Checkbox::new(
            &mut on,
            egui::RichText::new("Keep detail").size(12.5),
        ))
        .on_hover_text(
            "Keeps the detailed world beside this view, one camera; it follows two seconds after the last edit   V",
        );
    key_chip(ui, "V");
    if response.changed() {
        if session.blocks.set_keep_detail(on) {
            session.stale = true;
        }
        return true;
    }
    false
}

/// A thin upright line between the bar's groups.
fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 30.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(5.0),
        Stroke::new(1.0, BORDER),
    );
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
