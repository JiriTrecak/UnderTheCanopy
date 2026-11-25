//! The block editor's tools as one table ([`TOOLS`]): each tool's name, key, how it
//! strokes, its brush's size, the subtools it works in and what it does in the view (its
//! [`Tool`] hooks). Adding a map tool is a row here, a variant of [`BlockTool`] and the
//! hooks in its own module; the toolbar, the keys, `[` `]` and the view read the row.

use super::frame::{Frame, Pass};
use super::toolbar::Sub;
use super::{
    BlockOp, Drag, State, blocks_tool, curve, detail, lights, outlines, patch, placement, ramps,
    scatter, select,
};
use crate::map::Session;
use egui::Key;
use glam::Vec3;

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
    /// What the catalog places (bases, units, buildings, camps, scenery, cameras), clicked
    /// where it goes.
    Place,
    /// The corners of the blocks under the brush where a plateau's edge turns, cut at
    /// 45° so outlines round off (Shift: uncut).
    Round,
    /// Picks what is placed: drag to move it, Q and E to turn it, Delete to remove it.
    #[default]
    Select,
    /// Sculpts the tops of the blocks (D122): hills, slopes and hollows within a level.
    Shape,
    /// The light layer (M7): picks placed lights to edit them.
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
    pub fn named(name: &str) -> Option<Self> {
        TOOLS
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .map(|t| t.tool)
    }

    /// Its row of the table.
    pub fn spec(self) -> &'static ToolSpec {
        TOOLS
            .iter()
            .find(|t| t.tool == self)
            .expect("every tool has a row in TOOLS")
    }

    /// Whether it paints cell by cell (a radius in cells, outlines filled cell by cell).
    pub fn cellwise(self) -> bool {
        self.spec().cellwise
    }

    /// Whether it works along a stroke rather than a box (`brush`: B's brush or lasso on).
    pub fn strokes(self, brush: bool) -> bool {
        match self.spec().strokes {
            Strokes::Always => true,
            Strokes::Never => false,
            Strokes::Brush => brush,
        }
    }
}

/// Whether a tool works along a stroke or over a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strokes {
    Always,
    Never,
    /// Along a stroke while B's brush or lasso is on, else over a box.
    Brush,
}

/// How a tool takes the pointer's presses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clicks {
    /// Drags and clicks, finished by the view ([`Tool::finish`]).
    Drag,
    /// A stamp: a click, or a press let go, lays it where it shows (no drag).
    Stamp,
    /// It takes its own clicks and drags ([`Tool::clicks`]: the curve tools).
    Own,
}

/// A key, with Shift or without.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bind {
    pub key: Key,
    pub shift: bool,
}

impl Bind {
    const fn plain(key: Key) -> Self {
        Self { key, shift: false }
    }

    const fn shift(key: Key) -> Self {
        Self { key, shift: true }
    }

    /// As the flyouts show it: `⇧O`, `R`.
    pub fn label(self) -> String {
        format!("{}{}", if self.shift { "⇧" } else { "" }, self.key.name())
    }
}

/// A brush's size: where in the state it lives, its range, and how the slider and `[` `]`
/// step it. The ring round the pointer, the stroke and the slider all read it.
#[derive(Debug)]
pub struct Size {
    pub least: f32,
    pub most: f32,
    /// The slider's step.
    pub step: f32,
    /// How far `[` and `]` move it.
    pub key_step: f32,
    /// Whole numbers only.
    pub whole: bool,
    /// What the slider's number is in (` m`, ` cells`).
    pub unit: &'static str,
    /// The slider's hover.
    pub hint: &'static str,
    pub of: fn(&mut State) -> &mut f32,
}

impl Size {
    pub fn value(&self, state: &mut State) -> f32 {
        *(self.of)(state)
    }

    /// `[` (`by` −1) or `]` (+1).
    pub fn grow(&self, state: &mut State, by: i32) {
        let value = (self.of)(state);
        *value = (*value + by as f32 * self.key_step).clamp(self.least, self.most);
    }

    /// Its slider in the panel.
    pub fn slider(&self, ui: &mut egui::Ui, state: &mut State) {
        let value = (self.of)(state);
        let slider = egui::Slider::new(value, self.least..=self.most).text("Size");
        let slider = if self.whole {
            slider.integer()
        } else {
            slider.step_by(f64::from(self.step))
        };
        ui.add(slider.suffix(self.unit)).on_hover_text(self.hint);
    }
}

const RADIUS: &str = "The brush's radius   [ ]";

/// The block tools' brush (0: the blocks the stroke crosses).
pub const BLOCKS: Size = Size {
    least: 0.0,
    most: 32.0,
    step: 1.0,
    key_step: 2.0,
    whole: true,
    unit: " m",
    hint: "The brush's radius; 0 takes the blocks the stroke crosses   [ ]",
    of: |s| &mut s.tools.blocks_radius,
};
/// Cells, Walls and Grass: whole cells.
pub const CELLS: Size = Size {
    least: 1.0,
    most: 16.0,
    step: 1.0,
    key_step: 1.0,
    whole: true,
    unit: " cells",
    hint: RADIUS,
    of: |s| &mut s.tools.cells_radius,
};
pub const GROUND: Size = Size {
    least: 0.5,
    most: 24.0,
    step: 0.5,
    key_step: 0.5,
    whole: false,
    unit: " m",
    hint: RADIUS,
    of: |s| &mut s.tools.ground_brush.radius,
};
pub const SHAPE: Size = Size {
    least: 2.0,
    most: 64.0,
    step: 1.0,
    key_step: 2.0,
    whole: false,
    unit: " m",
    hint: RADIUS,
    of: |s| &mut s.tools.shape_radius,
};
pub const DETAIL: Size = Size {
    least: 0.0,
    most: detail::WIDEST,
    step: 0.25,
    key_step: 0.5,
    whole: false,
    unit: " m",
    hint: RADIUS,
    of: |s| &mut s.tools.detail.radius,
};
pub const SCATTER: Size = Size {
    least: 1.0,
    most: scatter::WIDEST,
    step: 0.5,
    key_step: 1.0,
    whole: false,
    unit: " m",
    hint: RADIUS,
    of: |s| &mut s.tools.scatter.radius,
};
pub const PATCH: Size = Size {
    least: 1.0,
    most: patch::WIDEST,
    step: 0.5,
    key_step: 1.0,
    whole: false,
    unit: " m",
    hint: RADIUS,
    of: |s| &mut s.tools.patch.radius,
};

/// A tool's row of [`TOOLS`].
pub struct ToolSpec {
    pub tool: BlockTool,
    pub name: &'static str,
    /// The key that picks it. Tools share keys, one with Shift (W Level, Shift W River);
    /// Shift with a key no tool takes with Shift picks the tool without it.
    pub key: Bind,
    /// The subtool its key enters with it, when that is not simply its home (C and
    /// Shift C enter Kinds, P Gameplay).
    pub enters: Option<Sub>,
    pub strokes: Strokes,
    pub clicks: Clicks,
    /// It paints cell by cell (a radius in cells, outlines filled cell by cell).
    pub cellwise: bool,
    /// It checks what it puts down or moves as the game would (the simulation's terrain).
    pub checks: bool,
    pub size: &'static Size,
    /// The subtools it works in, Layout's first ([`super::toolbar::home`] picks the one
    /// the mode shows, else the last that admits it).
    pub subs: &'static [Sub],
    /// Its key pressed again while it is the tool (Ramp: straight or natural edges).
    pub again: Option<fn(&mut State)>,
    /// What it does in the view.
    pub hooks: &'static dyn Tool,
}

/// Keys that do something other than pick a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extra {
    /// Shift L: the light layer with every tool.
    LightLayer,
    /// Shift S: Layout's Measure.
    Measure,
}

pub const EXTRAS: [(Bind, Extra); 2] = [
    (Bind::shift(Key::L), Extra::LightLayer),
    (Bind::shift(Key::S), Extra::Measure),
];

const fn row(
    tool: BlockTool,
    name: &'static str,
    key: Bind,
    strokes: Strokes,
    subs: &'static [Sub],
    hooks: &'static dyn Tool,
) -> ToolSpec {
    ToolSpec {
        tool,
        name,
        key,
        enters: None,
        strokes,
        clicks: Clicks::Drag,
        cellwise: false,
        checks: false,
        size: &BLOCKS,
        subs,
        again: None,
        hooks,
    }
}

/// Every tool, in the order subtools list them (a subtool's first is its own).
pub const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        checks: true,
        ..row(
            BlockTool::Select,
            "Select",
            Bind::plain(Key::S),
            Strokes::Never,
            &[],
            &select::Hooks,
        )
    },
    ToolSpec {
        clicks: Clicks::Own,
        ..row(
            BlockTool::Outline,
            "Outline",
            Bind::shift(Key::O),
            Strokes::Never,
            &[Sub::Outlines],
            &outlines::Hooks,
        )
    },
    ToolSpec {
        clicks: Clicks::Stamp,
        again: Some(ramps::switch_edges),
        ..row(
            BlockTool::Ramp,
            "Ramp",
            Bind::plain(Key::R),
            Strokes::Never,
            &[Sub::Ramps, Sub::Edges],
            &ramps::Hooks,
        )
    },
    ToolSpec {
        clicks: Clicks::Own,
        ..row(
            BlockTool::River,
            "River",
            Bind::shift(Key::W),
            Strokes::Never,
            &[Sub::Rivers],
            &curve::RIVERS,
        )
    },
    ToolSpec {
        clicks: Clicks::Own,
        ..row(
            BlockTool::Hill,
            "Hill",
            Bind::shift(Key::K),
            Strokes::Never,
            &[Sub::Hills],
            &curve::HILLS,
        )
    },
    row(
        BlockTool::Raise,
        "Raise",
        Bind::plain(Key::Z),
        Strokes::Brush,
        &[Sub::Levels],
        &blocks_tool::BLOCKS,
    ),
    row(
        BlockTool::Level,
        "Level",
        Bind::plain(Key::W),
        Strokes::Brush,
        &[Sub::Levels],
        &blocks_tool::BLOCKS,
    ),
    row(
        BlockTool::Slope,
        "Slope",
        Bind::plain(Key::J),
        Strokes::Always,
        &[Sub::Edges],
        &blocks_tool::Slope,
    ),
    row(
        BlockTool::Cut,
        "Cut",
        Bind::plain(Key::T),
        Strokes::Never,
        &[Sub::Edges],
        &blocks_tool::CUT,
    ),
    row(
        BlockTool::Round,
        "Round",
        Bind::plain(Key::O),
        Strokes::Brush,
        &[Sub::Edges],
        &blocks_tool::BLOCKS,
    ),
    ToolSpec {
        size: &SHAPE,
        ..row(
            BlockTool::Shape,
            "Shape",
            Bind::plain(Key::K),
            Strokes::Always,
            &[Sub::Sculpt],
            &blocks_tool::Shape,
        )
    },
    ToolSpec {
        enters: Some(Sub::Kinds),
        ..row(
            BlockTool::Paint,
            "Paint",
            Bind::shift(Key::C),
            Strokes::Brush,
            &[Sub::Kinds, Sub::Water],
            &blocks_tool::BLOCKS,
        )
    },
    ToolSpec {
        enters: Some(Sub::Kinds),
        cellwise: true,
        size: &CELLS,
        ..row(
            BlockTool::Cells,
            "Cells",
            Bind::plain(Key::C),
            Strokes::Always,
            &[Sub::Kinds, Sub::Water],
            &blocks_tool::BRUSHES,
        )
    },
    ToolSpec {
        size: &GROUND,
        ..row(
            BlockTool::Ground,
            "Ground",
            Bind::plain(Key::D),
            Strokes::Always,
            &[Sub::Soil],
            &blocks_tool::BRUSHES,
        )
    },
    ToolSpec {
        cellwise: true,
        size: &CELLS,
        ..row(
            BlockTool::Walls,
            "Walls",
            Bind::plain(Key::F),
            Strokes::Always,
            &[Sub::CliffFace],
            &blocks_tool::BRUSHES,
        )
    },
    ToolSpec {
        size: &DETAIL,
        ..row(
            BlockTool::Detail,
            "Detail",
            Bind::plain(Key::N),
            Strokes::Always,
            &[Sub::Details],
            &detail::Hooks,
        )
    },
    ToolSpec {
        cellwise: true,
        size: &CELLS,
        ..row(
            BlockTool::Grass,
            "Grass",
            Bind::plain(Key::A),
            Strokes::Always,
            &[Sub::Grass],
            &blocks_tool::BRUSHES,
        )
    },
    ToolSpec {
        size: &SCATTER,
        ..row(
            BlockTool::Scatter,
            "Scatter",
            Bind::plain(Key::U),
            Strokes::Always,
            &[Sub::Scatter],
            &scatter::Hooks,
        )
    },
    ToolSpec {
        size: &PATCH,
        ..row(
            BlockTool::Patch,
            "Patch",
            Bind::shift(Key::U),
            Strokes::Always,
            &[Sub::Patch],
            &patch::Hooks,
        )
    },
    ToolSpec {
        enters: Some(Sub::Gameplay),
        checks: true,
        ..row(
            BlockTool::Place,
            "Place",
            Bind::plain(Key::P),
            Strokes::Never,
            &[
                Sub::Places,
                Sub::Plants,
                Sub::Scenery,
                Sub::Cameras,
                Sub::Gameplay,
            ],
            &placement::Hooks,
        )
    },
    row(
        BlockTool::Lights,
        "Lights",
        Bind::plain(Key::L),
        Strokes::Never,
        &[Sub::Lights],
        &lights::Hooks,
    ),
];

/// The tool (or extra) a key picks: the row with exactly its Shift, else the one without.
pub fn bound(key: Key, shift: bool) -> Option<Result<&'static ToolSpec, Extra>> {
    let exact = |shifted: bool| {
        TOOLS.iter().find(|t| {
            t.key
                == Bind {
                    key,
                    shift: shifted,
                }
        })
    };
    if let Some((_, extra)) = EXTRAS.iter().find(|(b, _)| *b == Bind { key, shift }) {
        return Some(Err(*extra));
    }
    exact(shift).or_else(|| exact(false)).map(Ok)
}

/// Picks `spec`'s tool by its key: again, the subtool it enters (with the tool kept for
/// it), or the tool itself with its category.
pub fn choose(state: &mut State, spec: &ToolSpec) {
    if state.tool == spec.tool
        && let Some(again) = spec.again
    {
        again(state);
        return;
    }
    match spec.enters {
        Some(sub) => {
            state.memory.remember(sub, spec.tool);
            super::toolbar::enter_sub(state, sub);
        }
        None => {
            state.tool = spec.tool;
            state.category = super::toolbar::home(state).0;
        }
    }
}

/// What a tool does in the view, frame by frame. Every hook has a default that does
/// nothing, so a tool implements what it uses. The view calls the current tool's hooks
/// in this order: [`Tool::keys`], [`Tool::hover`] or [`Tool::drag`], [`Tool::pointed`],
/// [`Tool::begin`] and [`Tool::finish`] as the pointer presses and lets go,
/// [`Tool::clicks`], then [`Tool::overlay`].
pub trait Tool: Sync {
    /// Its own keys while the pointer is over the map (Q and E).
    fn keys(&self, _session: &mut Session, _input: &egui::InputState, _pass: &mut Pass) {}

    /// `[` or `]` (`by` −1 or +1) when it steps something other than its brush's size;
    /// whether it did.
    fn grow(&self, _state: &mut State, _by: i32) -> bool {
        false
    }

    /// What the pointer over column `c` at ground point `p` shows while no drag is under
    /// way; `op` is the block operation a click there would do.
    fn hover(
        &self,
        _session: &mut Session,
        _f: &Frame,
        _pass: &mut Pass,
        _op: &mut BlockOp,
        _c: (i32, i32),
        _p: Vec3,
    ) {
    }

    /// A drag under way, `op` following it, the pointer at ground point `p`.
    fn drag(
        &self,
        _session: &mut Session,
        _f: &Frame,
        _pass: &mut Pass,
        _op: &BlockOp,
        _drag: &Drag,
        _p: Vec3,
    ) {
    }

    /// After the hover or the drag: what follows from where the pointer is.
    fn pointed(&self, _session: &mut Session, _f: &Frame, _pass: &mut Pass) {}

    /// A drag beginning at ground point `p`, pressed at `origin` on screen: the height at
    /// which it takes hold of what it moves, if it does.
    fn begin(
        &self,
        _session: &mut Session,
        _f: &Frame,
        _origin: Option<egui::Pos2>,
        _p: Vec3,
    ) -> Option<f32> {
        None
    }

    /// A drag or a click done: `op` over what it covered, `grabbed` when the drag held
    /// what it moves.
    fn finish(
        &self,
        _session: &mut Session,
        _f: &Frame,
        _pass: &mut Pass,
        _op: BlockOp,
        _grabbed: bool,
    ) {
    }

    /// Its own clicks and drags ([`Clicks::Own`]).
    fn clicks(&self, _session: &mut Session, _f: &Frame, _pass: &mut Pass) {}

    /// What it holds drawn over the map once the strokes are done, and the keys that act
    /// on it (Delete, Escape).
    fn overlay(&self, _session: &mut Session, _f: &Frame, _pass: &mut Pass) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each key picks one tool (with Shift or without) and every tool has a name of its
    /// own, so the table cannot bind a key twice.
    #[test]
    fn keys_and_names_are_unique() {
        for (i, a) in TOOLS.iter().enumerate() {
            for b in &TOOLS[i + 1..] {
                assert_ne!(a.key, b.key, "{:?} and {:?}", a.tool, b.tool);
                assert_ne!(a.name, b.name);
                assert_ne!(a.tool, b.tool);
            }
        }
        for (bind, _) in EXTRAS {
            assert!(TOOLS.iter().all(|t| t.key != bind));
        }
    }
}
