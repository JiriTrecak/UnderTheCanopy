//! The map editor's toolbar (D142): the tools' categories on a vertical bar at the left
//! of the view (Select | Terrain, Ground, Foliage, Doodads | Map, Debug), the chosen
//! category's subtools beside it, and which block tool each subtool works with. The
//! chosen tool's settings are the map panel's (`settings.rs`, `strip.rs`).
//!
//! The category and subtool follow the block tool: a tool picked by its key, by a
//! capture or by the panel takes its category and subtool with it ([`reconcile`]); Map
//! and Debug keep Select working in the view while their panel shows.

use super::catalog::Section;
use super::{BlockTool, Placing, State};
use crate::icons::{self, Icon};
use crate::theme::*;
use canopy_content::map::blocks::BlockKind;
use egui::{Align2, FontId, Id, Order, Rect, Sense, Stroke, Ui, pos2, vec2};

/// The toolbar's categories, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Category {
    #[default]
    Select,
    Terrain,
    Ground,
    Foliage,
    Doodads,
    /// The map's own settings (the panel only).
    Map,
    /// Views and overlays for checking the map (the panel only).
    Debug,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Select,
        Category::Terrain,
        Category::Ground,
        Category::Foliage,
        Category::Doodads,
        Category::Map,
        Category::Debug,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Category::Select => "Select",
            Category::Terrain => "Terrain",
            Category::Ground => "Ground",
            Category::Foliage => "Foliage",
            Category::Doodads => "Doodads",
            Category::Map => "Map",
            Category::Debug => "Debug",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(name))
    }

    fn icon(self) -> Icon {
        match self {
            Category::Select => Icon::Select,
            Category::Terrain => Icon::Terrain,
            Category::Ground => Icon::Ground,
            Category::Foliage => Icon::Foliage,
            Category::Doodads => Icon::Doodads,
            Category::Map => Icon::Settings,
            Category::Debug => Icon::Debug,
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Category::Select => {
                "Click, Shift-click or drag a box to select; drag to move, Q and E turn, Delete removes"
            }
            Category::Terrain => "Levels, edges, sculpting, kinds of ground and water",
            Category::Ground => "The ground's soils, the cliffs' faces and ground details",
            Category::Foliage => "Grass, plants and scattered ground cover",
            Category::Doodads => "Starts, resources, camps, units, scenery, lights and cameras",
            Category::Map => "The map's name, size, look, sun, players, symmetry and script",
            Category::Debug => "Pathing, a reference picture, the lights and the minimap",
        }
    }

    /// Its number key.
    pub fn key(self) -> egui::Key {
        match self {
            Category::Select => egui::Key::Num1,
            Category::Terrain => egui::Key::Num2,
            Category::Ground => egui::Key::Num3,
            Category::Foliage => egui::Key::Num4,
            Category::Doodads => egui::Key::Num5,
            Category::Map => egui::Key::Num6,
            Category::Debug => egui::Key::Num7,
        }
    }

    fn number(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0) + 1
    }

    pub fn subs(self) -> &'static [Sub] {
        match self {
            Category::Terrain => &[Sub::Levels, Sub::Edges, Sub::Sculpt, Sub::Kinds, Sub::Water],
            Category::Ground => &[Sub::Soil, Sub::CliffFace, Sub::Details],
            Category::Foliage => &[Sub::Grass, Sub::Plants, Sub::Scatter, Sub::Patch],
            Category::Doodads => &[Sub::Gameplay, Sub::Scenery, Sub::Lights, Sub::Cameras],
            Category::Select | Category::Map | Category::Debug => &[],
        }
    }

    /// Where its remembered subtool is kept ([`Memory::subs`]).
    fn slot(self) -> Option<usize> {
        match self {
            Category::Terrain => Some(0),
            Category::Ground => Some(1),
            Category::Foliage => Some(2),
            Category::Doodads => Some(3),
            _ => None,
        }
    }
}

/// A category's subtools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    /// Raise and lower (Shift), Level.
    Levels,
    /// Ramp, Slope, Cut, Round.
    Edges,
    /// Shape's brushes.
    Sculpt,
    /// Ground, forest floor, rock and the void, by whole blocks or cell by cell.
    Kinds,
    /// Shallow and deep water and ice, by whole blocks or cell by cell.
    Water,
    Soil,
    CliffFace,
    Details,
    Grass,
    /// Place with foliage scenery.
    Plants,
    /// The Scatter brush (D164): a set's scenery at a density.
    Scatter,
    /// The Patch tool (D169): a procedural patch as one object.
    Patch,
    /// Place with what plays: starts, nodes, camps, units, buildings, items, breakables.
    Gameplay,
    /// Place with the other scenery.
    Scenery,
    Lights,
    /// Place with a mission's camera.
    Cameras,
}

impl Sub {
    pub fn name(self) -> &'static str {
        match self {
            Sub::Levels => "Levels",
            Sub::Edges => "Edges",
            Sub::Sculpt => "Sculpt",
            Sub::Kinds => "Kinds",
            Sub::Water => "Water",
            Sub::Soil => "Soil",
            Sub::CliffFace => "Cliff face",
            Sub::Details => "Details",
            Sub::Grass => "Grass",
            Sub::Plants => "Plants",
            Sub::Scatter => "Scatter",
            Sub::Patch => "Patch",
            Sub::Gameplay => "Gameplay",
            Sub::Scenery => "Scenery",
            Sub::Lights => "Lights",
            Sub::Cameras => "Cameras",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Sub::Levels => Icon::Raise,
            Sub::Edges => Icon::Ramp,
            Sub::Sculpt => Icon::Shape,
            Sub::Kinds => Icon::Paint,
            Sub::Water => Icon::Wave,
            Sub::Soil => Icon::Ground,
            Sub::CliffFace => Icon::Wall,
            Sub::Details => Icon::Detail,
            Sub::Grass => Icon::Grass,
            Sub::Plants => Icon::Foliage,
            Sub::Scatter => Icon::Scatter,
            Sub::Patch => Icon::Patch,
            Sub::Gameplay => Icon::Place,
            Sub::Scenery => Icon::World,
            Sub::Lights => Icon::Light,
            Sub::Cameras => Icon::Camera,
        }
    }

    /// Its keys, as the flyout shows them.
    fn keys(self) -> &'static str {
        match self {
            Sub::Levels => "Z W",
            Sub::Edges => "R J T O",
            Sub::Sculpt => "K",
            Sub::Kinds => "⇧C C",
            Sub::Soil => "D",
            Sub::CliffFace => "F",
            Sub::Details => "N",
            Sub::Grass => "A",
            Sub::Scatter => "U",
            Sub::Patch => "⇧U",
            Sub::Gameplay => "P",
            Sub::Lights => "L",
            Sub::Water | Sub::Plants | Sub::Scenery | Sub::Cameras => "",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Sub::Levels => "Raise or lower blocks a level (Z, Shift lowers); Level them (W)",
            Sub::Edges => "Ramps (R), slopes (J), diagonal cuts (T) and rounded corners (O)",
            Sub::Sculpt => "Hills, slopes and hollows within a level (K)",
            Sub::Kinds => {
                "Ground, forest floor, rock or void: whole blocks (Shift C) or cell by cell (C)"
            }
            Sub::Water => "Shallow and deep water and ice: whole blocks or cell by cell",
            Sub::Soil => "The ground's soils, cell by cell (D)",
            Sub::CliffFace => "The cliffs' wall texture, cell by cell (F)",
            Sub::Details => "Stones, pebbles, stains and leaves on the ground (N)",
            Sub::Grass => "The biome's grass, cell by cell (A)",
            Sub::Plants => "Trees, ferns, reeds and vines",
            Sub::Scatter => "Clover, moss, lily pads: a set's scenery brushed on (U)",
            Sub::Patch => "A grove of forest floor painted as one patch (Shift U)",
            Sub::Gameplay => {
                "Starts, resource nodes, camps, buildings, units, items, breakables (P)"
            }
            Sub::Scenery => "Rocks, masses and props",
            Sub::Lights => "The placed lights: colour, strength, reach, flicker (L)",
            Sub::Cameras => "A mission's saved cameras",
        }
    }

    pub fn category(self) -> Category {
        Category::ALL
            .into_iter()
            .find(|c| c.subs().contains(&self))
            .unwrap_or_default()
    }

    /// The tools it works with; the first is its own when it has no other.
    pub fn tools(self) -> &'static [BlockTool] {
        match self {
            Sub::Levels => &[BlockTool::Raise, BlockTool::Level],
            Sub::Edges => &[
                BlockTool::Ramp,
                BlockTool::Slope,
                BlockTool::Cut,
                BlockTool::Round,
            ],
            Sub::Sculpt => &[BlockTool::Shape],
            Sub::Kinds | Sub::Water => &[BlockTool::Paint, BlockTool::Cells],
            Sub::Soil => &[BlockTool::Ground],
            Sub::CliffFace => &[BlockTool::Walls],
            Sub::Details => &[BlockTool::Detail],
            Sub::Grass => &[BlockTool::Grass],
            Sub::Scatter => &[BlockTool::Scatter],
            Sub::Patch => &[BlockTool::Patch],
            Sub::Plants | Sub::Gameplay | Sub::Scenery | Sub::Cameras => &[BlockTool::Place],
            Sub::Lights => &[BlockTool::Lights],
        }
    }

    /// What Place puts down with it.
    pub fn section(self) -> Option<Section> {
        match self {
            Sub::Plants => Some(Section::Plants),
            Sub::Gameplay => Some(Section::Gameplay),
            Sub::Scenery => Some(Section::Scenery),
            Sub::Cameras => Some(Section::Cameras),
            _ => None,
        }
    }
}

/// Whether `kind` is one of Water's (the rest are Kinds').
pub fn watery(kind: BlockKind) -> bool {
    matches!(kind, BlockKind::Shallow | BlockKind::Deep | BlockKind::Ice)
}

/// What each category and subtool last held, to come back to.
#[derive(Debug, Clone)]
pub struct Memory {
    /// The subtool of Terrain, Ground, Foliage and Doodads.
    pub subs: [Sub; 4],
    pub levels: BlockTool,
    pub edges: BlockTool,
    /// Kinds and Water work cell by cell (Cells) rather than by whole blocks (Paint).
    pub kinds_cells: bool,
    pub water_cells: bool,
    /// The kinds Kinds and Water lay: (whole blocks, cells).
    pub land: (BlockKind, BlockKind),
    pub water: (BlockKind, BlockKind),
    /// What Place last put down in each section.
    pub placing: Vec<(Section, Placing)>,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            subs: [Sub::Levels, Sub::Soil, Sub::Grass, Sub::Gameplay],
            levels: BlockTool::Raise,
            edges: BlockTool::Ramp,
            kinds_cells: false,
            water_cells: false,
            land: (BlockKind::Rock, BlockKind::Rock),
            water: (BlockKind::Shallow, BlockKind::Ice),
            placing: Vec::new(),
        }
    }
}

/// The category and subtool the current tool belongs to.
pub fn home(state: &State) -> (Category, Option<Sub>) {
    let sub = match state.tool {
        BlockTool::Select => return (Category::Select, None),
        BlockTool::Raise | BlockTool::Level => Sub::Levels,
        BlockTool::Ramp | BlockTool::Slope | BlockTool::Cut | BlockTool::Round => Sub::Edges,
        BlockTool::Shape => Sub::Sculpt,
        BlockTool::Paint if watery(state.kind) => Sub::Water,
        BlockTool::Cells if watery(state.cell_kind) => Sub::Water,
        BlockTool::Paint | BlockTool::Cells => Sub::Kinds,
        BlockTool::Ground => Sub::Soil,
        BlockTool::Walls => Sub::CliffFace,
        BlockTool::Detail => Sub::Details,
        BlockTool::Grass => Sub::Grass,
        BlockTool::Scatter => Sub::Scatter,
        BlockTool::Patch => Sub::Patch,
        BlockTool::Lights => Sub::Lights,
        BlockTool::Place => match state.catalog.section_of(&state.placing) {
            Some(Section::Plants) => Sub::Plants,
            Some(Section::Scenery) => Sub::Scenery,
            Some(Section::Cameras) => Sub::Cameras,
            _ => Sub::Gameplay,
        },
    };
    (sub.category(), Some(sub))
}

/// The subtool shown for the current category.
pub fn sub(state: &State) -> Option<Sub> {
    state.category.slot().map(|s| state.memory.subs[s])
}

/// Keeps the category and subtool with the tool (Map and Debug keep Select working),
/// and remembers what the subtool holds.
pub fn reconcile(state: &mut State) {
    let (category, sub) = home(state);
    let passive = matches!(state.category, Category::Map | Category::Debug)
        && state.tool == BlockTool::Select;
    if !passive {
        state.category = category;
        if let (Some(sub), Some(slot)) = (sub, category.slot()) {
            state.memory.subs[slot] = sub;
        }
    }
    let memory = &mut state.memory;
    match (sub, state.tool) {
        (Some(Sub::Levels), tool) => memory.levels = tool,
        (Some(Sub::Edges), tool) => memory.edges = tool,
        (Some(Sub::Kinds), tool) => {
            memory.kinds_cells = tool == BlockTool::Cells;
            if !watery(state.kind) {
                memory.land.0 = state.kind;
            }
            if !watery(state.cell_kind) {
                memory.land.1 = state.cell_kind;
            }
        }
        (Some(Sub::Water), tool) => {
            memory.water_cells = tool == BlockTool::Cells;
            if watery(state.kind) {
                memory.water.0 = state.kind;
            }
            if watery(state.cell_kind) {
                memory.water.1 = state.cell_kind;
            }
        }
        _ => {}
    }
    if state.tool == BlockTool::Place
        && let Some(section) = state.catalog.section_of(&state.placing)
    {
        let placing = state.placing.clone();
        match memory.placing.iter_mut().find(|(s, _)| *s == section) {
            Some(slot) => slot.1 = placing,
            None => memory.placing.push((section, placing)),
        }
    }
}

/// Picks `category`: its last subtool, or Select for Select, Map and Debug.
pub fn enter(state: &mut State, category: Category) {
    state.category = category;
    match category.slot() {
        Some(slot) => {
            let sub = state.memory.subs[slot];
            enter_sub(state, sub);
        }
        None => state.tool = BlockTool::Select,
    }
}

/// Picks `sub` with the tool and kinds or placement it last held.
pub fn enter_sub(state: &mut State, sub: Sub) {
    let category = sub.category();
    state.category = category;
    if let Some(slot) = category.slot() {
        state.memory.subs[slot] = sub;
    }
    let memory = state.memory.clone();
    match sub {
        Sub::Levels => {
            if !sub.tools().contains(&state.tool) {
                state.tool = memory.levels;
            }
        }
        Sub::Edges => {
            if !sub.tools().contains(&state.tool) {
                state.tool = memory.edges;
            }
        }
        Sub::Kinds => {
            state.tool = if memory.kinds_cells {
                BlockTool::Cells
            } else {
                BlockTool::Paint
            };
            (state.kind, state.cell_kind) = memory.land;
        }
        Sub::Water => {
            state.tool = if memory.water_cells {
                BlockTool::Cells
            } else {
                BlockTool::Paint
            };
            (state.kind, state.cell_kind) = memory.water;
        }
        Sub::Plants | Sub::Gameplay | Sub::Scenery | Sub::Cameras => {
            state.tool = BlockTool::Place;
            let section = sub.section().unwrap_or(Section::Gameplay);
            if state.catalog.section_of(&state.placing) != Some(section) {
                let kept = memory
                    .placing
                    .iter()
                    .find(|(s, _)| *s == section)
                    .map(|(_, p)| p.clone());
                if let Some(placing) = kept.or_else(|| state.catalog.first(section)) {
                    state.placing = placing;
                }
            }
        }
        other => state.tool = other.tools()[0],
    }
}

/// One of the bar's buttons: its icon over its name, the chosen one in the accent.
fn category_button(ui: &mut Ui, category: Category, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(52.0, 46.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, category.name())
    });
    let hovered = response.hovered();
    let painter = ui.painter();
    if on {
        painter.rect(
            rect,
            8,
            ACCENT_FILL,
            Stroke::new(1.0, ACCENT),
            egui::StrokeKind::Inside,
        );
    } else if hovered {
        painter.rect_filled(rect, 8, SELECTED);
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
        icons::square(pos2(rect.center().x, rect.top() + 17.0), 19.0),
        category.icon(),
        color,
    );
    painter.text(
        pos2(rect.center().x, rect.bottom() - 9.0),
        Align2::CENTER_CENTER,
        category.name(),
        FontId::proportional(9.5),
        color,
    );
    response.on_hover_text(format!(
        "{}   {}\n{}",
        category.name(),
        category.number(),
        category.hint()
    ))
}

/// One subtool in the flyout: its icon, its name and its keys.
fn sub_button(ui: &mut Ui, sub: Sub, on: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(148.0, 30.0), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, sub.name()));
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
    }
    let color = if on {
        ACCENT_TEXT
    } else if hovered {
        TEXT
    } else {
        SOFT
    };
    icons::paint(
        painter,
        icons::square(pos2(rect.left() + 17.0, rect.center().y), 16.0),
        sub.icon(),
        color,
    );
    painter.text(
        pos2(rect.left() + 33.0, rect.center().y),
        Align2::LEFT_CENTER,
        sub.name(),
        FontId::proportional(12.5),
        color,
    );
    if !sub.keys().is_empty() {
        painter.text(
            pos2(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            sub.keys(),
            FontId::monospace(10.0),
            if on { ACCENT_TEXT } else { FAINT },
        );
    }
    response.on_hover_text(sub.hint())
}

fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(52.0, 9.0), Sense::hover());
    ui.painter().hline(
        rect.x_range().shrink(8.0),
        rect.center().y,
        Stroke::new(1.0, BORDER),
    );
}

/// The bar at the left of `view`, centred on its height, and the chosen category's
/// subtools beside it.
pub(super) fn show(ctx: &egui::Context, state: &mut State, root: &str, view: Rect) {
    let mut chosen = None;
    let mut at = None;
    let bar = egui::Area::new(Id::new(("map-toolbar", root)))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_CENTER)
        .fixed_pos(view.left_center() + vec2(12.0, 0.0))
        .constrain_to(view)
        .show(ctx, |ui| {
            super::strip_frame()
                .inner_margin(egui::Margin::symmetric(5, 6))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
                    ui.vertical(|ui| {
                        for category in Category::ALL {
                            if matches!(category, Category::Terrain | Category::Map) {
                                separator(ui);
                            }
                            let on = state.category == category;
                            let response = category_button(ui, category, on);
                            if on {
                                at = Some(response.rect);
                            }
                            if response.clicked() {
                                chosen = Some(category);
                                at = Some(response.rect);
                            }
                        }
                    });
                });
        });
    if let Some(category) = chosen {
        enter(state, category);
    }
    let subs = state.category.subs();
    let (Some(button), false) = (at, subs.is_empty()) else {
        return;
    };
    let current = sub(state);
    let mut picked = None;
    egui::Area::new(Id::new(("map-subtools", root)))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_TOP)
        .fixed_pos(pos2(bar.response.rect.right() + 6.0, button.top() - 6.0))
        .constrain_to(view)
        .show(ctx, |ui| {
            super::strip_frame()
                .inner_margin(egui::Margin::same(5))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    ui.vertical(|ui| {
                        for &sub in subs {
                            if sub_button(ui, sub, current == Some(sub)).clicked() {
                                picked = Some(sub);
                            }
                        }
                    });
                });
        });
    if let Some(sub) = picked {
        enter_sub(state, sub);
    }
}
