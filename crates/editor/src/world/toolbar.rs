//! The map editor's modes and toolbar (D142, D191): three modes along the top of the view
//! (Layout, Terrain, Detail), each with its own tools on a vertical bar at the left of the
//! view (Select | the mode's tools | Map, Debug), a category's subtools beside it when it
//! has several, and which block tool each subtool works with. The chosen tool's settings
//! are the map panel's (`settings.rs`, `strip.rs`).
//!
//! The mode, category and subtool follow the block tool: a tool picked by its key, by a
//! capture or by the panel takes its category and subtool with it, and its mode when the
//! mode shown has no place for it ([`reconcile`]); Map and Debug keep Select working in
//! the view while their panel shows.

use super::catalog::Section;
use super::{BlockTool, Placing, State};
use crate::icons::{self, Icon};
use crate::theme::*;
use canopy_content::map::blocks::BlockKind;
use egui::{Align2, FontId, Id, Order, Rect, Sense, Stroke, Ui, pos2, vec2};

/// The map editor's modes, along the top of the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// The map planned from above (`layout`): outlines, ramps and placements over a
    /// picture of its heights.
    Layout,
    /// The blocks in 3D: levels, edges, sculpting, kinds and water.
    #[default]
    Terrain,
    /// The generated world: soils, cliff faces, details, grass, scatter, patches, scenery,
    /// lights and cameras.
    Detail,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Layout, Mode::Terrain, Mode::Detail];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Layout => "Layout",
            Mode::Terrain => "Terrain",
            Mode::Detail => "Detail",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(name))
    }

    pub fn icon(self) -> Icon {
        match self {
            Mode::Layout => Icon::Map,
            Mode::Terrain => Icon::Terrain,
            Mode::Detail => Icon::World,
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Mode::Layout => {
                "Plan the map from above: outlines, ramps, rivers, hills, starts and resources   F1"
            }
            Mode::Terrain => "The blocks: levels, edges, sculpting, kinds and water   F2",
            Mode::Detail => "The world: soils, faces, details, grass, scenery and lights   F3",
        }
    }

    /// Its key.
    pub fn key(self) -> egui::Key {
        match self {
            Mode::Layout => egui::Key::F1,
            Mode::Terrain => egui::Key::F2,
            Mode::Detail => egui::Key::F3,
        }
    }

    fn index(self) -> usize {
        match self {
            Mode::Layout => 0,
            Mode::Terrain => 1,
            Mode::Detail => 2,
        }
    }

    /// Its toolbar, top to bottom; the number keys pick them in this order.
    pub fn categories(self) -> &'static [Category] {
        match self {
            Mode::Layout => &[
                Category::Select,
                Category::Measure,
                Category::Outlines,
                Category::Ramps,
                Category::Rivers,
                Category::Hills,
                Category::Places,
                Category::Map,
            ],
            Mode::Terrain => &[
                Category::Select,
                Category::Levels,
                Category::Edges,
                Category::Sculpt,
                Category::Kinds,
                Category::Water,
                Category::Map,
                Category::Debug,
            ],
            Mode::Detail => &[
                Category::Select,
                Category::Ground,
                Category::Foliage,
                Category::Doodads,
                Category::Map,
                Category::Debug,
            ],
        }
    }
}

/// The toolbar's categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Category {
    #[default]
    Select,
    /// Layout's Select with the walking distances and times between what is selected.
    Measure,
    /// Layout's curves (D191).
    Outlines,
    /// Layout's ramps (D160).
    Ramps,
    /// Layout's rivers and hills (D191).
    Rivers,
    Hills,
    /// Layout's placements: starts, bases, resources, camps.
    Places,
    Levels,
    Edges,
    Sculpt,
    Kinds,
    Water,
    Ground,
    Foliage,
    Doodads,
    /// The map's own settings (the panel only).
    Map,
    /// Views and overlays for checking the map (the panel only).
    Debug,
}

impl Category {
    pub const ALL: [Category; 17] = [
        Category::Select,
        Category::Measure,
        Category::Outlines,
        Category::Ramps,
        Category::Rivers,
        Category::Hills,
        Category::Places,
        Category::Levels,
        Category::Edges,
        Category::Sculpt,
        Category::Kinds,
        Category::Water,
        Category::Ground,
        Category::Foliage,
        Category::Doodads,
        Category::Map,
        Category::Debug,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Category::Select => "Select",
            Category::Measure => "Measure",
            Category::Outlines => "Outlines",
            Category::Ramps => "Ramps",
            Category::Rivers => "Rivers",
            Category::Hills => "Hills",
            Category::Places => "Place",
            Category::Levels => "Levels",
            Category::Edges => "Edges",
            Category::Sculpt => "Sculpt",
            Category::Kinds => "Kinds",
            Category::Water => "Water",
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
            Category::Measure => Icon::Measure,
            Category::Ground => Icon::Ground,
            Category::Foliage => Icon::Foliage,
            Category::Doodads => Icon::Doodads,
            Category::Map => Icon::Settings,
            Category::Debug => Icon::Debug,
            other => other.subs()[0].icon(),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Category::Select => {
                "Click, Shift-click or drag a box to select; drag to move, Q and E turn, Delete removes"
            }
            Category::Measure => {
                "Select, with the walk between what is selected and its time at a hero's speed (Shift S)"
            }
            Category::Ground => "The ground's soils, the cliffs' faces and ground details",
            Category::Foliage => "Grass, plants and scattered ground cover",
            Category::Doodads => "Starts, resources, camps, units, scenery, lights and cameras",
            Category::Map => "The map's name, size, look, sun, players, symmetry and script",
            Category::Debug => "Pathing, a reference picture, the lights and the minimap",
            other => other.subs()[0].hint(),
        }
    }

    /// The modes whose toolbar holds it; a tool of it picked in another mode shows the
    /// first.
    pub fn modes(self) -> &'static [Mode] {
        match self {
            Category::Select | Category::Map => &Mode::ALL,
            Category::Debug => &[Mode::Terrain, Mode::Detail],
            Category::Measure
            | Category::Outlines
            | Category::Ramps
            | Category::Rivers
            | Category::Hills
            | Category::Places => &[Mode::Layout],
            Category::Levels
            | Category::Edges
            | Category::Sculpt
            | Category::Kinds
            | Category::Water => &[Mode::Terrain],
            Category::Ground | Category::Foliage | Category::Doodads => &[Mode::Detail],
        }
    }

    pub fn subs(self) -> &'static [Sub] {
        match self {
            Category::Outlines => &[Sub::Outlines],
            Category::Ramps => &[Sub::Ramps],
            Category::Rivers => &[Sub::Rivers],
            Category::Hills => &[Sub::Hills],
            Category::Places => &[Sub::Places],
            Category::Levels => &[Sub::Levels],
            Category::Edges => &[Sub::Edges],
            Category::Sculpt => &[Sub::Sculpt],
            Category::Kinds => &[Sub::Kinds],
            Category::Water => &[Sub::Water],
            Category::Ground => &[Sub::Soil, Sub::CliffFace, Sub::Details],
            Category::Foliage => &[Sub::Grass, Sub::Plants, Sub::Scatter, Sub::Patch],
            Category::Doodads => &[Sub::Gameplay, Sub::Scenery, Sub::Lights, Sub::Cameras],
            Category::Select | Category::Measure | Category::Map | Category::Debug => &[],
        }
    }

    /// Where its remembered subtool is kept ([`Memory::subs`]): the categories with a
    /// flyout of several.
    fn slot(self) -> Option<usize> {
        match self {
            Category::Ground => Some(0),
            Category::Foliage => Some(1),
            Category::Doodads => Some(2),
            _ => None,
        }
    }

    /// The title over its subtool's name in the panel: the category, or the mode for a
    /// category that is one tool.
    pub fn over(self, mode: Mode) -> &'static str {
        if self.subs().len() == 1 {
            mode.name()
        } else {
            self.name()
        }
    }
}

/// A category's subtools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    /// Raise and lower (Shift), Level.
    Levels,
    /// Cliffs and plateaus as curves (D191), in Layout.
    Outlines,
    /// Ramp objects (D160), in Layout.
    Ramps,
    /// Rivers as open curves (D191), in Layout.
    Rivers,
    /// Hills as closed curves (D191), in Layout.
    Hills,
    /// Place with what plays (starts, bases, resources, camps), in Layout.
    Places,
    /// Ramp, Slope, Cut, Round.
    Edges,
    /// Shape's brushes.
    Sculpt,
    /// Ground, forest floor, rock and the void, over an area or with the fine brush.
    Kinds,
    /// Shallow and deep water and ice, over an area or with the fine brush.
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
            Sub::Outlines => "Outlines",
            Sub::Ramps => "Ramps",
            Sub::Rivers => "Rivers",
            Sub::Hills => "Hills",
            Sub::Places => "Place",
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
            Sub::Outlines => Icon::Outline,
            Sub::Ramps => Icon::Ramp,
            Sub::Rivers => Icon::River,
            Sub::Hills => Icon::Hill,
            Sub::Places => Icon::Place,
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
            Sub::Outlines => "⇧O",
            Sub::Ramps => "R",
            Sub::Rivers => "⇧W",
            Sub::Hills => "⇧K",
            Sub::Places => "P",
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
            Sub::Outlines => "Cliffs and plateaus drawn as curves, at a level (Shift O)",
            Sub::Ramps => "A ramp laid on a cliff's edge, falling straight out from it (R)",
            Sub::Rivers => "Rivers drawn as curves: surface, width and depth per point (Shift W)",
            Sub::Hills => "Hills drawn as closed curves: height and falloff (Shift K)",
            Sub::Places => "Starts, bases, resources and camps (P)",
            Sub::Edges => "Ramps (R), slopes (J), diagonal cuts (T) and rounded corners (O)",
            Sub::Sculpt => "Hills, slopes and hollows within a level (K)",
            Sub::Kinds => {
                "Ground, forest floor, rock or void: over an area (Shift C) or brushed (C)"
            }
            Sub::Water => "Shallow and deep water and ice: over an area or brushed",
            Sub::Soil => "The ground's soils, cell by cell (D)",
            Sub::CliffFace => "The cliffs' wall texture, cell by cell (F)",
            Sub::Details => "Stones, pebbles, stains and leaves on the ground (N)",
            Sub::Grass => "The biome's grass, cell by cell (A)",
            Sub::Plants => "Trees, ferns, reeds and vines",
            Sub::Scatter => "Clover, moss, ferns: a set's scenery brushed on (U)",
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
            Sub::Outlines => &[BlockTool::Outline],
            Sub::Ramps => &[BlockTool::Ramp],
            Sub::Rivers => &[BlockTool::River],
            Sub::Hills => &[BlockTool::Hill],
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
            Sub::Plants | Sub::Gameplay | Sub::Places | Sub::Scenery | Sub::Cameras => {
                &[BlockTool::Place]
            }
            Sub::Lights => &[BlockTool::Lights],
        }
    }

    /// What Place puts down with it.
    pub fn section(self) -> Option<Section> {
        match self {
            Sub::Plants => Some(Section::Plants),
            Sub::Gameplay | Sub::Places => Some(Section::Gameplay),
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

/// What each mode, category and subtool last held, to come back to.
#[derive(Debug, Clone)]
pub struct Memory {
    /// The category each mode last showed.
    pub modes: [Category; 3],
    /// The subtool of Ground, Foliage and Doodads.
    pub subs: [Sub; 3],
    pub levels: BlockTool,
    pub edges: BlockTool,
    /// Kinds and Water work with the fine brush (Cells) rather than over an area (Paint).
    pub kinds_cells: bool,
    pub water_cells: bool,
    /// The kinds Kinds and Water lay: (over an area, brushed).
    pub land: (BlockKind, BlockKind),
    pub water: (BlockKind, BlockKind),
    /// What Place last put down in each section.
    pub placing: Vec<(Section, Placing)>,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            modes: [Category::Outlines, Category::Select, Category::Select],
            subs: [Sub::Soil, Sub::Grass, Sub::Gameplay],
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

/// The category and subtool the current tool belongs to, in the mode shown where it has
/// a place there.
pub fn home(state: &State) -> (Category, Option<Sub>) {
    let layout = state.mode == Mode::Layout;
    let sub = match state.tool {
        BlockTool::Select => return (Category::Select, None),
        BlockTool::Raise | BlockTool::Level => Sub::Levels,
        BlockTool::Outline => Sub::Outlines,
        BlockTool::River => Sub::Rivers,
        BlockTool::Hill => Sub::Hills,
        BlockTool::Ramp if layout => Sub::Ramps,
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
            _ if layout => Sub::Places,
            _ => Sub::Gameplay,
        },
    };
    (sub.category(), Some(sub))
}

/// The subtool shown for the current category.
pub fn sub(state: &State) -> Option<Sub> {
    match state.category.subs() {
        [] => None,
        [one] => Some(*one),
        _ => state.category.slot().map(|s| state.memory.subs[s]),
    }
}

/// Keeps the category, subtool and mode with the tool (Map, Debug and Measure keep
/// Select working), and remembers what the subtool holds.
pub fn reconcile(state: &mut State) {
    let (category, sub) = home(state);
    let passive = matches!(
        state.category,
        Category::Map | Category::Debug | Category::Measure
    ) && state.tool == BlockTool::Select;
    if !passive {
        // A tool the mode shown has no place for shows its own mode (its view kept).
        if !category.modes().contains(&state.mode) {
            state.mode = category.modes()[0];
        }
        state.category = category;
        if let (Some(sub), Some(slot)) = (sub, category.slot()) {
            state.memory.subs[slot] = sub;
        }
    }
    state.memory.modes[state.mode.index()] = state.category;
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

/// Shows `mode` with the tool it last held and its own view: Layout its sheet, Terrain
/// the blocks, Detail the generated world (Keep detail and pathing stay as they are).
pub fn enter_mode(state: &mut State, mode: Mode) {
    if state.mode == mode {
        return;
    }
    state.memory.modes[state.mode.index()] = state.category;
    state.mode = mode;
    let category = state.memory.modes[mode.index()];
    enter(state, category);
    if state.settle_view() {
        state.restage = true;
    }
}

/// Picks `category`: its last subtool, or Select for Select, Measure, Map and Debug.
pub fn enter(state: &mut State, category: Category) {
    if !category.modes().contains(&state.mode) {
        state.mode = category.modes()[0];
    }
    state.category = category;
    match sub_of(state, category) {
        Some(sub) => enter_sub(state, sub),
        None => state.tool = BlockTool::Select,
    }
}

/// The subtool `category` shows: its one, or the one it last held.
fn sub_of(state: &State, category: Category) -> Option<Sub> {
    match category.subs() {
        [] => None,
        [one] => Some(*one),
        _ => category.slot().map(|s| state.memory.subs[s]),
    }
}

/// Picks `sub` with the tool and kinds or placement it last held.
pub fn enter_sub(state: &mut State, sub: Sub) {
    let category = sub.category();
    if !category.modes().contains(&state.mode) {
        state.mode = category.modes()[0];
    }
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
        Sub::Plants | Sub::Gameplay | Sub::Places | Sub::Scenery | Sub::Cameras => {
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
fn category_button(ui: &mut Ui, category: Category, number: usize, on: bool) -> egui::Response {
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
        number,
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

/// The number keys: the mode's categories in the bar's order.
pub const NUMBERS: [egui::Key; 9] = [
    egui::Key::Num1,
    egui::Key::Num2,
    egui::Key::Num3,
    egui::Key::Num4,
    egui::Key::Num5,
    egui::Key::Num6,
    egui::Key::Num7,
    egui::Key::Num8,
    egui::Key::Num9,
];

/// The bar at the left of `view`, centred on its height, and the chosen category's
/// subtools beside it when it has several.
pub(super) fn show(ctx: &egui::Context, state: &mut State, root: &str, view: Rect) {
    let mut chosen = None;
    let mut at = None;
    let categories = state.mode.categories();
    // Select (and Layout's Measure under it) apart from the mode's tools.
    let tools_from = categories
        .iter()
        .position(|c| !matches!(c, Category::Select | Category::Measure))
        .unwrap_or(1);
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
                        for (i, &category) in categories.iter().enumerate() {
                            if i == tools_from || category == Category::Map {
                                separator(ui);
                            }
                            let on = state.category == category;
                            let response = category_button(ui, category, i + 1, on);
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
    let (Some(button), true) = (at, subs.len() > 1) else {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Every tool has a home in some mode's toolbar, and picking it there keeps it.
    #[test]
    fn every_tool_lives_in_a_mode() {
        for tool in BlockTool::ALL {
            let mut state = State {
                tool,
                ..State::default()
            };
            reconcile(&mut state);
            assert_eq!(state.tool, tool);
            assert!(
                state.mode.categories().contains(&state.category),
                "{tool:?} in {:?}",
                state.mode
            );
        }
        // Ramp stays in Layout there, and in Terrain from Detail.
        let mut state = State {
            tool: BlockTool::Ramp,
            mode: Mode::Layout,
            ..State::default()
        };
        reconcile(&mut state);
        assert_eq!(
            (state.mode, state.category),
            (Mode::Layout, Category::Ramps)
        );
        state.mode = Mode::Detail;
        reconcile(&mut state);
        assert_eq!(
            (state.mode, state.category),
            (Mode::Terrain, Category::Edges)
        );
        // A mode comes back with the tool it held.
        let mut state = State::default();
        enter_mode(&mut state, Mode::Layout);
        assert_eq!(state.tool, BlockTool::Outline);
        enter_mode(&mut state, Mode::Terrain);
        enter(&mut state, Category::Levels);
        reconcile(&mut state);
        assert_eq!(state.tool, BlockTool::Raise);
        enter_mode(&mut state, Mode::Detail);
        assert_eq!(state.tool, BlockTool::Select);
        enter_mode(&mut state, Mode::Terrain);
        assert_eq!(state.tool, BlockTool::Raise);
        // Measure is Layout's Select, kept while Select is the tool.
        enter(&mut state, Category::Measure);
        reconcile(&mut state);
        assert_eq!(
            (state.mode, state.category, state.tool),
            (Mode::Layout, Category::Measure, BlockTool::Select)
        );
    }
}
