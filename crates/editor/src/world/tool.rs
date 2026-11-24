//! The block editor's tools: what each is called, its key and how it strokes.

/// The block editor's tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlockTool {
    /// Each block in the dragged area one level up (Shift: down).
    Raise,
    /// The dragged area to the level of the block the drag began on.
    Level,
    /// The dragged area to the chosen kind.
    Paint,
    /// A ramp laid on a cliff's edge (D160), locking onto the nearest spot where it fits
    /// (Shift: the ramp under the pointer taken away).
    Ramp,
    /// A diagonal cut at the clicked corner (again or Shift: removed).
    Cut,
    /// Kinds brushed cell by cell, levels kept (Shift: ground).
    Cells,
    /// Starts, amber sites and creep camps, clicked where they go.
    Place,
    /// The corners of the blocks under the brush where a plateau's edge turns, cut at
    /// 45° so outlines round off (Shift: uncut).
    Round,
    /// Picks a start, an amber site, a camp or a placed prop: drag to move it, Delete to
    /// remove it.
    #[default]
    Select,
    /// Sculpts the tops of the blocks (D122): hills, slopes and hollows within a level.
    Shape,
    /// The light layer (M7): picks placed lights and the sun to edit them.
    Lights,
    /// The ground painted cell by cell (D125): the biome's soils (Shift: its base).
    Ground,
    /// The walls' texture painted cell by cell (D125): a wall takes the cell at its top
    /// (Shift: the biome's own wall).
    Walls,
    /// Grass painted cell by cell (D127): the biome's grass kinds (Shift: clears it).
    Grass,
    /// Clears an old hill (D128, D157): a click levels the whole hill under the pointer
    /// flat. Hills are ramps with natural edges now (D160).
    Slope,
    /// Ground details (D133) brushed on: stones, pebbles, stains, leaves (Shift: erases).
    Detail,
    /// A scatter set's scenery brushed on at a density (D164): clover, moss, ferns
    /// (Shift: takes the set's pieces away).
    Scatter,
    /// A procedural patch painted as one object (D169): its outline brushed on (Shift
    /// cuts), its recipe laying scenery and soft ground by distance from its edge.
    Patch,
    /// Cliffs and plateaus drawn as curves (D191): an outline's points clicked down, its
    /// level and kind in the panel (`outlines`).
    Outline,
    /// Rivers drawn as open curves (D191): a surface, width and depth at each point
    /// (`rivers`).
    River,
    /// Hills drawn as closed curves (D191): a height and a falloff (`hills`).
    Hill,
}

impl BlockTool {
    pub(super) const ALL: [BlockTool; 21] = [
        BlockTool::Shape,
        BlockTool::Raise,
        BlockTool::Level,
        BlockTool::Paint,
        BlockTool::Ramp,
        BlockTool::Cut,
        BlockTool::Cells,
        BlockTool::Place,
        BlockTool::Round,
        BlockTool::Select,
        BlockTool::Lights,
        BlockTool::Ground,
        BlockTool::Walls,
        BlockTool::Grass,
        BlockTool::Slope,
        BlockTool::Detail,
        BlockTool::Scatter,
        BlockTool::Patch,
        BlockTool::Outline,
        BlockTool::River,
        BlockTool::Hill,
    ];

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(name))
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            BlockTool::Raise => "Raise",
            BlockTool::Level => "Level",
            BlockTool::Paint => "Paint",
            BlockTool::Ramp => "Ramp",
            BlockTool::Cut => "Cut",
            BlockTool::Cells => "Cells",
            BlockTool::Place => "Place",
            BlockTool::Round => "Round",
            BlockTool::Select => "Select",
            BlockTool::Shape => "Shape",
            BlockTool::Lights => "Lights",
            BlockTool::Ground => "Ground",
            BlockTool::Walls => "Walls",
            BlockTool::Grass => "Grass",
            BlockTool::Slope => "Slope",
            BlockTool::Detail => "Detail",
            BlockTool::Scatter => "Scatter",
            BlockTool::Patch => "Patch",
            BlockTool::Outline => "Outline",
            BlockTool::River => "River",
            BlockTool::Hill => "Hill",
        }
    }

    /// Whether it paints cell by cell (a radius in cells, outlines filled cell by cell).
    pub fn cellwise(self) -> bool {
        matches!(self, BlockTool::Cells | BlockTool::Walls | BlockTool::Grass)
    }

    pub(super) fn key(self) -> egui::Key {
        match self {
            // Q and E turn Select's selection (D142).
            BlockTool::Raise => egui::Key::Z,
            // Shift W: River.
            BlockTool::Level | BlockTool::River => egui::Key::W,
            // Shift C: Cells' kinds by whole blocks.
            BlockTool::Paint => egui::Key::C,
            BlockTool::Ramp => egui::Key::R,
            BlockTool::Cut => egui::Key::T,
            BlockTool::Cells => egui::Key::C,
            BlockTool::Place => egui::Key::P,
            // Shift O: Outline.
            BlockTool::Round | BlockTool::Outline => egui::Key::O,
            BlockTool::Select => egui::Key::S,
            // Shift K: Hill.
            BlockTool::Shape | BlockTool::Hill => egui::Key::K,
            BlockTool::Lights => egui::Key::L,
            BlockTool::Ground => egui::Key::D,
            BlockTool::Walls => egui::Key::F,
            BlockTool::Grass => egui::Key::A,
            BlockTool::Slope => egui::Key::J,
            BlockTool::Detail => egui::Key::N,
            // Shift U: Patch.
            BlockTool::Scatter | BlockTool::Patch => egui::Key::U,
        }
    }

    /// Whether the tool works along a stroke rather than a box.
    pub(super) fn strokes(self, brush: bool) -> bool {
        match self {
            BlockTool::Cells
            | BlockTool::Ground
            | BlockTool::Walls
            | BlockTool::Grass
            | BlockTool::Shape
            | BlockTool::Slope
            | BlockTool::Detail
            | BlockTool::Scatter
            | BlockTool::Patch => true,
            BlockTool::Ramp
            | BlockTool::Cut
            | BlockTool::Place
            | BlockTool::Select
            | BlockTool::Lights
            | BlockTool::Outline
            | BlockTool::River
            | BlockTool::Hill => false,
            _ => brush,
        }
    }
}
