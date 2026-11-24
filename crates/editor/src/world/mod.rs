//! The block editor (D80): a map is shaped as blocks, one per cell (D190), and its
//! heights, water and closed cells are made from them: raise and lower, set a level, paint
//! a kind, ramps laid on a cliff's edge as objects (`ramps`, D160), diagonal cuts, and the
//! face each cliff takes. Block tools work on a dragged box or along a brush stroke. The
//! Generated view (G) shows the world the biome makes of the blocks.
//!
//! Every edit changes the blocks, makes the map's grids from them (`Blocks::apply`) and
//! becomes one undo step: the blocks and closed cells whole, heights and water as patches
//! over what changed.

pub mod bases;
pub mod brush_preview;
pub mod cameras;
pub mod catalog;
pub mod curve;
pub mod detail;
mod features;
pub mod gallery;
pub mod hills;
pub mod layout;
pub mod lights;
pub mod lock;
pub mod mesh;
mod minimap;
pub mod outlines;
pub mod palette;
pub mod patch;
pub mod picking;
pub mod presets;
pub mod ramp;
pub mod ramps;
pub mod reference;
pub mod rivers;
pub mod scatter;
pub mod script;
pub mod sculpt;
pub mod settings;
pub mod slope;
mod strip;
pub mod toolbar;

use crate::document::{Command, Sample};
use crate::map::Session;
use crate::map::tools::Picked;
use crate::map::view::{Out, matrices, navigate, pick, project, step};
use crate::theme::*;
use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{Block, BlockKind, Blocks, Cut, MAX_LEVEL};
use egui::{Color32, Rect, RichText, Sense, Stroke as Line, Ui, pos2};
use glam::{Vec2, Vec3};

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
    const ALL: [BlockTool; 21] = [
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

    fn name(self) -> &'static str {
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

    fn key(self) -> egui::Key {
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
    fn strokes(self, brush: bool) -> bool {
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

/// What Place puts down (the catalog's entries, `catalog.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placing {
    /// A unit or building: the Place tool's owner's, or no one's when it is neutral.
    Definition(String),
    /// A camp of these creeps.
    Camp(crate::map::tools::Composition),
    /// Player `n`'s main base (D167; moved here when the map has one).
    MainBase(u8),
    /// An expansion: a hall spot and its fruit, nobody's.
    Expansion,
    /// A piece of scenery.
    Scenery(String),
    /// A mission's saved camera, looking at where it is placed.
    Camera,
}

impl Default for Placing {
    fn default() -> Self {
        Placing::MainBase(1)
    }
}

/// A placement's twin in the mirror, made once the map has taken the first.
#[derive(Debug, Clone)]
pub struct Twin {
    pub placing: Placing,
    pub at: [f32; 2],
    pub owner: u8,
    /// The store generation the map was loaded at when the first was placed.
    pub after: Option<u64>,
}

/// Edits repeated in a mirror of the map, for fair maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Symmetry {
    #[default]
    None,
    /// Turned half round the map's middle (two players across a diagonal).
    Point,
    /// Mirrored left to right.
    MirrorX,
    /// Mirrored top to bottom.
    MirrorZ,
}

impl Symmetry {
    const ALL: [Symmetry; 4] = [
        Symmetry::None,
        Symmetry::Point,
        Symmetry::MirrorX,
        Symmetry::MirrorZ,
    ];

    fn name(self) -> &'static str {
        match self {
            Symmetry::None => "Off",
            Symmetry::Point => "Point",
            Symmetry::MirrorX => "Left–right",
            Symmetry::MirrorZ => "Top–bottom",
        }
    }

    /// A world point's twin on a map of `size` cells.
    pub fn point(self, p: [f32; 2], size: u32) -> [f32; 2] {
        let s = size as f32;
        match self {
            Symmetry::None => p,
            Symmetry::Point => [s - p[0], s - p[1]],
            Symmetry::MirrorX => [s - p[0], p[1]],
            Symmetry::MirrorZ => [p[0], s - p[1]],
        }
    }

    /// A column's twin among `side` columns per side.
    fn column(self, c: (i32, i32), side: i32) -> (i32, i32) {
        match self {
            Symmetry::None => c,
            Symmetry::Point => (side - 1 - c.0, side - 1 - c.1),
            Symmetry::MirrorX => (side - 1 - c.0, c.1),
            Symmetry::MirrorZ => (c.0, side - 1 - c.1),
        }
    }

    /// `op` done in the mirror.
    fn op(self, op: &BlockOp, size: u32, side: i32) -> BlockOp {
        BlockOp {
            from: self.column(op.from, side),
            to: self.column(op.to, side),
            point: op.point.map(|p| self.point(p, size)),
            path: op.path.iter().map(|p| self.point(*p, size)).collect(),
            ..op.clone()
        }
    }
}

/// A drag in progress: the column it began on, the one it is over, and its stroke.
#[derive(Debug, Clone)]
pub struct Drag {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub path: Vec<[f32; 2]>,
    /// A Select drag that took hold of the selection: the height where the pointer's ray
    /// met it. The path then follows the pointer over that level plane, so a raised thing
    /// (a mass on a rim, over a drop) stays under the pointer.
    pub grab: Option<f32>,
}

/// The block editor's state in a map's session.
/// What the block view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    /// The blocks themselves.
    #[default]
    Blocks,
    /// The world the biome generates from them.
    Generated,
    /// Each cell green where ground units can walk, grey where they cannot.
    Pathing,
    /// The blocks and the generated world side by side, one camera; the world follows
    /// the blocks a moment after the last edit.
    Split,
    /// A campaign mission's tech: the race's tree with its state in the mission
    /// (`crate::campaign::tech`).
    Tech,
}

impl View {
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "blocks" => Some(View::Blocks),
            "generated" => Some(View::Generated),
            "pathing" => Some(View::Pathing),
            "split" => Some(View::Split),
            "tech" => Some(View::Tech),
            _ => None,
        }
    }
}

/// Which panels round the map view show (the maps editor's own layout): the map's panel
/// on the right (its settings, or what is selected) and the minimap in the view's corner.
/// The library is the shell's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panels {
    pub properties: bool,
    pub minimap: bool,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            properties: true,
            minimap: true,
        }
    }
}

impl Panels {
    fn id() -> egui::Id {
        egui::Id::new("map-panels")
    }

    pub fn get(ctx: &egui::Context) -> Self {
        ctx.data_mut(|d| d.get_temp(Self::id()).unwrap_or_default())
    }

    pub fn set(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }
}

/// Where Ramp's ramp goes for a pointer cell, stamp and map generation.
#[derive(Debug, Clone)]
pub struct RampHover {
    key: ((i32, i32), canopy_content::map::ramp::Stamp, Option<u64>),
    found: Option<canopy_content::map::ramp::Located>,
}

#[derive(Debug, Clone)]
pub struct State {
    pub tool: BlockTool,
    /// The map editor's mode (Layout, Terrain, Detail), kept with the map's session.
    pub mode: toolbar::Mode,
    /// A mode change showed another view: the scene is placed again.
    pub restage: bool,
    /// The Layout mode's view and readouts.
    pub layout: layout::Layout,
    /// The toolbar's category (D142), and what its categories and subtools last held.
    pub category: toolbar::Category,
    pub memory: toolbar::Memory,
    /// The mission script's view is open (the Map panel's Lua).
    pub script_open: bool,
    /// The script window's API search.
    pub script_search: String,
    /// Open the Ground textures window on the next frame (D171).
    pub open_ground: bool,
    /// The kind Paint and Cells lay down.
    pub kind: BlockKind,
    pub cell_kind: BlockKind,
    /// The soil Ground paints, and the soils the map's biome offers: (value, name,
    /// texture).
    pub ground: u8,
    pub grounds: Vec<(u8, String, String)>,
    /// The wall Walls paints, and the walls the map's biome offers: (value, name).
    pub wall: u8,
    pub walls: Vec<(u8, String)>,
    /// The grass Grass paints, and the kinds the map's biome offers: (value, name).
    pub grass: u8,
    pub grasses: Vec<(u8, String)>,
    /// Block tools follow a brush stroke instead of a box (B).
    pub brush: bool,
    /// Block tools and Cells fill the loop a drag draws (B again).
    pub lasso: bool,
    /// The brush's radius in metres: for block tools (0: the blocks the stroke crosses),
    /// and for Cells.
    pub radius: u8,
    pub cell_radius: u8,
    /// Shape's brush and its radius in metres.
    pub sculpt: sculpt::Sculpt,
    pub shape_radius: f32,
    /// Ground's brush (D188): its radius in metres, how much a stroke paints (0–1) and
    /// the outer share of the radius over which it fades.
    pub paint_radius: f32,
    pub paint_strength: f32,
    pub paint_falloff: f32,
    /// How much of the brush its flecks take away, 0–1 (the Speckle preset).
    pub paint_noise: f32,
    /// Shape draws the ground's contours and where a house cannot stand.
    pub contours: bool,
    /// What Slope's last click would say (the level it levels a hill at).
    pub slope: slope::SlopeMode,
    pub slope_note: Option<String>,
    /// What Ramp lays (D160), and why it does not fit where the pointer is.
    pub ramp: canopy_content::map::ramp::Stamp,
    pub ramp_note: Option<String>,
    /// Where Ramp's ramp goes for the pointer: worked out again only when the pointer's
    /// cell, the stamp or the map change.
    pub ramp_hover: Option<RampHover>,
    /// The ramp Select holds (an index into the map's ramps).
    pub ramp_selected: Option<usize>,
    /// Why the panel's last change to it was refused.
    pub ramp_refused: Option<String>,
    /// The Detail brush (D133).
    pub detail: detail::Brush,
    /// The Scatter brush (D164).
    pub scatter: scatter::Brush,
    /// The Patch tool (D169).
    pub patch: patch::Tool,
    /// The Outline tool (D191).
    pub outline: outlines::Tool,
    /// The River and Hill tools (D191).
    pub river: rivers::Tool,
    pub hill: hills::Tool,
    /// The map's blocks as last decoded, and the load they came from (for what the view
    /// draws and hovers; edits decode them afresh).
    decoded: Option<(Option<u64>, std::sync::Arc<Blocks>)>,
    pub drag: Option<Drag>,
    /// What the view shows: the mode's own (Terrain the blocks, Detail the generated
    /// world, Layout its sheet), split with the generated world while Keep detail is on,
    /// or where ground units can walk (H) or a mission's tech (U) over it.
    pub view: View,
    /// Keep detail (V): Layout and Terrain show the generated world beside their own.
    pub keep_detail: bool,
    /// In the split view, whether the pointer works in the right pane (the generated
    /// world); kept through a drag.
    pub right_pane: bool,
    pub placing: Placing,
    /// Who placed units and buildings belong to: 0 no one, else that player.
    pub owner: u8,
    /// Place and move scenery and cameras freely instead of metre by metre (X); units and
    /// camps keep cell centres, buildings, starts and nodes the building lattice.
    pub free: bool,
    /// What Place can put down, and where its picker stands: category, group, search.
    pub catalog: catalog::Catalog,
    pub place_category: usize,
    pub place_group: usize,
    pub place_search: String,
    /// What Select holds.
    pub selection: Vec<(Picked, String)>,
    /// Where Select's last click landed: a click again there takes the next of what lies
    /// under it (`picking::cycled`).
    pub last_click: Option<egui::Pos2>,
    /// What a click of Select would pick where the pointer is (its hover), and how many
    /// things lie there.
    pub hovered: Option<(Picked, String)>,
    pub hovered_count: usize,
    /// What the right click's menu is open on (Lock, D175).
    pub context: Option<(Picked, String)>,
    /// The map panel's state, and the biomes its picker offers.
    pub settings: settings::State,
    pub biomes: Vec<settings::BiomeInfo>,
    /// The atmospheres the map panel's picker offers, and the content they were read from.
    pub atmospheres: Vec<settings::AtmosphereInfo>,
    pub atmospheres_source: usize,
    /// The water profiles the map panel's picker offers (D171): id and name.
    pub waters: Vec<(String, String)>,
    /// The weathers the map panel's picker offers: id and name.
    pub weathers: Vec<(String, String)>,
    pub symmetry: Symmetry,
    pub twin: Option<Twin>,
    /// The minimap's picture, drawn again when the map changes.
    pub minimap: Option<minimap::Cache>,
    /// The block view's mesh in strips, kept between builds of the scene.
    pub mesh: mesh::MeshCache,
    /// The press under way began while a picker was open: it only closes the picker.
    pub dismissing: bool,
    /// While a drag is under way, the map shows what it will do: the terrain as it was
    /// before the drag, to go back to, what the preview last showed and the blocks it
    /// applied (the next preview applies only what differs from them).
    pub preview: Option<Preview>,
    /// The drag that just ended: the terrain its preview showed and the blocks it applied,
    /// for its step to apply only what differs (taken by the step, or dropped that frame).
    shown: Option<(Box<canopy_content::map::TerrainData>, Blocks)>,
    /// Write the map picker's picture on the next frame (the panel's button).
    pub write_picture: bool,
    /// The pictures of the strip's pickers, for the map's biome.
    pub palette: palette::Palette,
    /// Open the chosen tool's picker on the next frame (captures).
    pub open_picker: bool,
    /// The view looks through this saved camera; the editor's own camera to return to.
    pub looking: Option<(String, crate::map::Camera)>,
    /// A reference picture over the view, and the view presets (I).
    pub reference: reference::Reference,
    /// The light layer (M7): shown, what it has selected, its budget overlay.
    pub lights: lights::State,
    /// Why the last arrow-key nudge was refused, and when (`egui` time): the view says so
    /// for a moment.
    pub refused: Option<(String, f64)>,
    /// The view's last projection and rectangle (captures find world points on screen).
    pub last_view: Option<(glam::Mat4, Rect)>,
    /// What the hovered brush would lay, as last worked out (`brush_preview`).
    pub ghosts: brush_preview::Cache,
}

impl State {
    /// The view the mode shows: Detail the generated world; Layout and Terrain their own
    /// (Layout draws its sheet over the blocks' scene), split with the generated world
    /// while Keep detail is on.
    pub fn mode_view(&self) -> View {
        match self.mode {
            toolbar::Mode::Detail => View::Generated,
            _ if self.keep_detail => View::Split,
            _ => View::Blocks,
        }
    }

    /// Keeps the view the mode's own (Pathing and Tech stay over it); whether it changed.
    pub fn settle_view(&mut self) -> bool {
        let want = self.mode_view();
        if matches!(self.view, View::Pathing | View::Tech) || self.view == want {
            return false;
        }
        self.view = want;
        true
    }

    /// The view after switching `mode` (Pathing, Tech) on, or off back to the mode's own.
    pub fn toggle(&mut self, mode: View) -> View {
        if self.view == mode {
            self.mode_view()
        } else {
            mode
        }
    }

    /// Keep detail on or off (none in Detail, which shows it already).
    pub fn set_keep_detail(&mut self, on: bool) -> bool {
        self.keep_detail = on;
        self.settle_view()
    }

    /// Shows `view`, rebuilding the scene when it changes.
    pub fn set_view(&mut self, view: View) -> bool {
        let changed = self.view != view;
        self.view = view;
        changed
    }
}

impl Default for State {
    fn default() -> Self {
        let mut state = Self {
            tool: BlockTool::default(),
            mode: toolbar::Mode::default(),
            restage: false,
            layout: layout::Layout::default(),
            category: toolbar::Category::default(),
            memory: toolbar::Memory::default(),
            script_open: false,
            script_search: String::new(),
            open_ground: false,
            kind: BlockKind::default(),
            ground: 1,
            grounds: Vec::new(),
            wall: 0,
            walls: Vec::new(),
            grass: 1,
            grasses: Vec::new(),
            cell_kind: BlockKind::Ice,
            brush: false,
            lasso: false,
            radius: 6,
            cell_radius: 2,
            sculpt: sculpt::Sculpt::default(),
            shape_radius: 12.0,
            paint_radius: 3.0,
            paint_strength: 0.5,
            paint_falloff: 0.6,
            paint_noise: 0.0,
            contours: true,
            slope: slope::SlopeMode::default(),
            slope_note: None,
            ramp: canopy_content::map::ramp::Stamp::default(),
            ramp_note: None,
            ramp_hover: None,
            ramp_selected: None,
            ramp_refused: None,
            detail: detail::Brush::default(),
            scatter: scatter::Brush::default(),
            patch: patch::Tool::default(),
            outline: outlines::Tool::default(),
            river: rivers::Tool::default(),
            hill: hills::Tool::default(),
            decoded: None,
            drag: None,
            view: View::Blocks,
            keep_detail: false,
            right_pane: false,
            placing: Placing::default(),
            owner: 1,
            free: false,
            catalog: catalog::Catalog::default(),
            place_category: 0,
            place_group: 0,
            place_search: String::new(),
            selection: Vec::new(),
            last_click: None,
            hovered: None,
            hovered_count: 0,
            context: None,
            settings: settings::State::default(),
            biomes: Vec::new(),
            atmospheres: Vec::new(),
            atmospheres_source: 0,
            waters: Vec::new(),
            weathers: Vec::new(),
            symmetry: Symmetry::default(),
            twin: None,
            minimap: None,
            mesh: mesh::MeshCache::default(),
            dismissing: false,
            preview: None,
            shown: None,
            write_picture: false,
            palette: palette::Palette::default(),
            open_picker: false,
            looking: None,
            lights: lights::State::default(),
            reference: reference::Reference::default(),
            refused: None,
            last_view: None,
            ghosts: brush_preview::Cache::default(),
        };
        presets::remembered(&mut state);
        state
    }
}

/// A floating, bordered strip's frame (the tool strips', for other overlays on the view).
pub fn strip_frame() -> egui::Frame {
    strip::frame()
}

/// The map's blocks, when it has them.
pub fn blocks_of(session: &Session) -> Option<Blocks> {
    let map = session.map.as_ref()?;
    Blocks::of(&map.authoring.terrain)?.ok()
}

/// The map's blocks as the view shows them, decoded once a load of the map (what the
/// tools draw and hover over; an edit takes [`blocks_of`]).
pub fn blocks_seen(session: &mut Session) -> Option<std::sync::Arc<Blocks>> {
    if let Some((loaded, blocks)) = &session.blocks.decoded
        && *loaded == session.loaded_at
        && loaded.is_some()
    {
        return Some(blocks.clone());
    }
    let blocks = std::sync::Arc::new(blocks_of(session)?);
    session.blocks.decoded = Some((session.loaded_at, blocks.clone()));
    Some(blocks)
}

/// The map's blocks changed by `change` and checked as the map check does (outlines and
/// curves, D191), laid again and made into its grids: one undo step, or why not.
pub fn commit_curves(
    session: &mut Session,
    label: &str,
    change: impl FnOnce(&mut Blocks) -> Result<(), String>,
) -> Result<Option<crate::tabs::Edit>, String> {
    let blocks = blocks_of(session).ok_or("The map has no blocks")?;
    let mut after = blocks.clone();
    change(&mut after)?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    if let Some(problem) = canopy_content::map::outline::check(&after.outlines, size)
        .into_iter()
        .chain(canopy_content::map::curves::check(
            &after.curves,
            &after.outlines,
            size,
        ))
        .next()
    {
        return Err(problem);
    }
    Ok(commit(session, label, blocks, |b| *b = after))
}

/// Changes the map's blocks with `change`, makes its grids from them and returns the undo
/// step; `blocks` is what the map holds now (or the blocks to start from).
fn commit(
    session: &mut Session,
    label: &str,
    blocks: Blocks,
    change: impl FnOnce(&mut Blocks),
) -> Option<crate::tabs::Edit> {
    commit_grids(session, label, blocks, change, false)
}

/// [`commit`], and with `remade` a step too where only the grids the blocks make differ
/// (they were made by an older way of making them).
fn commit_grids(
    session: &mut Session,
    label: &str,
    mut blocks: Blocks,
    change: impl FnOnce(&mut Blocks),
    remade: bool,
) -> Option<crate::tabs::Edit> {
    let _span = tracing::info_span!("block_commit").entered();
    let shown = session.blocks.shown.take();
    let root = session.root.clone();
    let map = session.map.as_mut()?;
    let terrain = &mut map.authoring.terrain;
    let before = (
        terrain.heights.0.clone(),
        terrain.water_heights.0.clone(),
        terrain.blocks.clone(),
        terrain.shape.clone(),
        terrain.ramps.clone(),
        terrain.outlines.clone(),
        terrain.blocks_base.clone(),
        terrain.curves.clone(),
        terrain.water_flow.0.clone(),
    );
    let prior = blocks.clone();
    change(&mut blocks);
    // The outlines (D191) laid over the base layer again, the edit's cells in it.
    blocks.settle_outlines(&prior);
    match shown {
        // The drag's preview showed nearly this: only what differs is applied to it (the
        // same grids as applying the whole map).
        Some((mut shown, applied)) => {
            blocks.apply_changed(&applied, &mut shown);
            *terrain = *shown;
        }
        None => blocks.apply(terrain),
    }
    let grids_same =
        !remade || (terrain.heights.0 == before.0 && terrain.water_heights.0 == before.1);
    if terrain.blocks == before.2
        && terrain.shape == before.3
        && terrain.ramps == before.4
        && terrain.outlines == before.5
        && terrain.blocks_base == before.6
        && terrain.curves == before.7
        && terrain.water_flow.0 == before.8
        && grids_same
    {
        return None;
    }
    let vertices = terrain.vertices();
    let span = terrain.span();
    // The blocks as a patch over what changed (a block a cell, a few megabytes whole on
    // the largest map), or whole when the map had none.
    let blocks = terrain.blocks.clone().unwrap_or_default().0;
    let mut commands = match &before.2 {
        Some(old) if old.0.len() == blocks.len() => {
            patch(&root, "terrain/blocks.grid", &old.0, &blocks, span)
                .into_iter()
                .collect()
        }
        _ => vec![Command::Grid {
            document: format!("{root}/terrain/blocks.grid"),
            element: Sample::Rgba8,
            width: span,
            height: span,
            bytes: blocks,
        }],
    };
    commands.push(Command::Grid {
        document: format!("{root}/terrain/blocked.grid"),
        element: Sample::U8,
        width: span,
        height: span,
        bytes: terrain.blocked.clone().unwrap_or_default().0,
    });
    // The sculpted ground (D122), whole: a few megabytes at the largest.
    if let Some(shape) = &terrain.shape
        && terrain.shape != before.3
    {
        commands.push(Command::Grid {
            document: format!("{root}/terrain/shape.grid"),
            element: Sample::I16,
            width: canopy_content::map::shape::corners(terrain.size) as u32,
            height: canopy_content::map::shape::corners(terrain.size) as u32,
            bytes: shape.0.clone(),
        });
    } else if terrain.shape.is_none() && before.3.is_some() {
        commands.push(Command::Delete {
            document: format!("{root}/terrain/shape.grid"),
        });
    }
    // The ramps (D160), whole: a few lines of JSON.
    if terrain.ramps != before.4 {
        let document = format!("{root}/{}", canopy_content::map::package::RAMPS_FILE);
        let value = serde_json::to_value(&terrain.ramps).unwrap_or_default();
        commands.push(if terrain.ramps.is_empty() {
            Command::Delete { document }
        } else if before.4.is_empty() {
            Command::Create {
                document,
                value: serde_json::json!({ "ramps": value }),
            }
        } else {
            Command::Set {
                document,
                pointer: "/ramps".into(),
                value,
                at: None,
            }
        });
    }
    // The outlines (D191), whole: a few lines of JSON.
    if terrain.outlines != before.5 {
        let document = format!("{root}/{}", canopy_content::map::package::OUTLINES_FILE);
        let value = serde_json::to_value(&terrain.outlines).unwrap_or_default();
        commands.push(if terrain.outlines.is_empty() {
            Command::Delete { document }
        } else if before.5.is_empty() {
            Command::Create {
                document,
                value: serde_json::json!({ "outlines": value }),
            }
        } else {
            Command::Set {
                document,
                pointer: "/outlines".into(),
                value,
                at: None,
            }
        });
    }
    // The lakes, ramps on outlines, rivers and hills (D191), whole: a few lines of JSON.
    if terrain.curves != before.7 {
        let document = format!("{root}/{}", canopy_content::map::package::CURVES_FILE);
        let value = serde_json::to_value(&terrain.curves).unwrap_or_default();
        commands.push(if terrain.curves.is_empty() {
            Command::Delete { document }
        } else if before.7.is_empty() {
            Command::Create { document, value }
        } else {
            Command::Set {
                document,
                pointer: String::new(),
                value,
                at: None,
            }
        });
    }
    // The rivers' flow (D191), whole when it changed.
    if terrain.water_flow.0 != before.8 {
        commands.push(Command::Grid {
            document: format!("{root}/terrain/water-flow.grid"),
            element: Sample::Rgba8,
            width: span,
            height: span,
            bytes: terrain.water_flow.0.clone(),
        });
    }
    // The base layer under them, as a patch over what changed (whole when it is new).
    if terrain.blocks_base != before.6 {
        let document = format!("{root}/{}", canopy_content::map::package::BLOCKS_BASE_FILE);
        match (&before.6, &terrain.blocks_base) {
            (_, None) => commands.push(Command::Delete { document }),
            (Some(old), Some(new)) if old.0.len() == new.0.len() => commands.extend(patch(
                &root,
                canopy_content::map::package::BLOCKS_BASE_FILE,
                &old.0,
                &new.0,
                span,
            )),
            (_, Some(new)) => commands.push(Command::Grid {
                document,
                element: Sample::Rgba8,
                width: span,
                height: span,
                bytes: new.0.clone(),
            }),
        }
    }
    for (file, old, new) in [
        ("terrain/heights.grid", &before.0, &terrain.heights.0),
        (
            "terrain/water-heights.grid",
            &before.1,
            &terrain.water_heights.0,
        ),
    ] {
        if let Some(patch) = patch(&root, file, old, new, vertices) {
            commands.push(patch);
        }
    }
    session.own = true;
    session.stale = true;
    Some(step(session, label, commands))
}

/// Sets the map's ramps (D160) to `ramps`, making their ground again: one undo step.
pub fn set_ramps(
    session: &mut Session,
    label: &str,
    ramps: Vec<canopy_content::map::ramp::Ramp>,
) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    commit(session, label, blocks, |blocks| blocks.ramps = ramps)
}

/// Lays `ramp` (and its twin in the mirror, where it fits): one undo step.
pub fn place_ramp(
    session: &mut Session,
    ramp: canopy_content::map::ramp::Ramp,
) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let ramps = ramps::laid(&blocks, ramp, session.blocks.symmetry, size);
    set_ramps(session, "Lay a ramp", ramps)
}

/// Gives ramp `index` `stamp`'s size, cut and edges, its ground made again: one undo step,
/// or why it cannot.
pub fn change_ramp(
    session: &mut Session,
    index: usize,
    stamp: canopy_content::map::ramp::Stamp,
) -> Result<Option<crate::tabs::Edit>, String> {
    let blocks = blocks_of(session).ok_or("The map has no blocks")?;
    let ramps = ramps::changed(&blocks, index, stamp)?;
    Ok(set_ramps(session, "Change a ramp", ramps))
}

/// Takes ramp `index` away, the cliff standing as before: one undo step.
pub fn remove_ramp(session: &mut Session, index: usize) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    let mut ramps = blocks.ramps.clone();
    if index >= ramps.len() {
        return None;
    }
    ramps.remove(index);
    session.blocks.ramp_selected = None;
    set_ramps(session, "Remove a ramp", ramps)
}

/// Starts the session's map again from flat ground.
pub fn flatten(session: &mut Session) -> Option<crate::tabs::Edit> {
    let map = session.map.as_ref()?;
    let blocks = Blocks::flat(map.size);
    commit(session, "Flat blocks", blocks, |_| {})
}

/// Writes the sculpted offsets `values` (rows along x, in centimetres) from the corner
/// nearest world point `from` (D122): scripts and importers set the shape exactly. Locked
/// corners stay at their level and every value within range, as the map stores them.
pub fn set_shape(
    session: &mut Session,
    from: [f32; 2],
    values: &[Vec<i16>],
) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    commit(session, "Set ground shape", blocks, |blocks| {
        let n = blocks.corners() as i32;
        let b = canopy_content::map::shape::SHAPE_STEP as f32;
        let halo = MAP_HALO as f32;
        let i0 = ((from[0] + halo) / b).round() as i32;
        let j0 = ((from[1] + halo) / b).round() as i32;
        let shape = blocks
            .shape
            .get_or_insert_with(|| vec![0; (n * n) as usize]);
        for (dj, row) in values.iter().enumerate() {
            for (di, &v) in row.iter().enumerate() {
                let (i, j) = (i0 + di as i32, j0 + dj as i32);
                if i >= 0 && j >= 0 && i < n && j < n {
                    shape[(j * n + i) as usize] = v;
                }
            }
        }
    })
}

/// One block edit, as a drag of a tool does it.
#[derive(Debug, Clone)]
pub struct BlockOp {
    pub tool: BlockTool,
    /// Columns (inclusive) of the dragged area.
    pub from: (i32, i32),
    pub to: (i32, i32),
    /// Shift: lower for Raise, remove for Ramp and Cut.
    pub reverse: bool,
    pub kind: BlockKind,
    /// Level: the level to set (default: the level where the drag began).
    pub level: Option<u8>,
    /// Cut: the world point (x, z) whose nearest corner of `to` is cut; Ramp: where the
    /// ramp is centred (or, removing, a point on it).
    pub point: Option<[f32; 2]>,
    /// The stroke in world cells (x, z): a brush tool's line, the cells painted (or with
    /// `fill`, the outline filled).
    pub path: Vec<[f32; 2]>,
    /// Block tools follow `path` instead of the box.
    pub brush: bool,
    /// The brush's radius: blocks for block tools, cells for Cells.
    pub radius: f32,
    /// Cells: fill the polygon `path` instead of painting along it.
    pub fill: bool,
    /// Shape: its brush.
    pub sculpt: Option<sculpt::Sculpt>,
    /// Ground: the soil painted (0 the base, n the biome's ground layer n); Walls: the wall
    /// (0 the biome's, n its wall n); Grass: the kind (n the biome's grass n).
    pub ground: u8,
    /// Slope: which side of the edge gives way.
    pub slope: slope::SlopeMode,
    /// Ramp: what it stamps, centred on `point`.
    pub ramp: ramp::Stamp,
}

impl BlockOp {
    /// An op over the box `from`–`to`.
    pub fn new(tool: BlockTool, from: (i32, i32), to: (i32, i32)) -> Self {
        Self {
            tool,
            from,
            to,
            reverse: false,
            kind: BlockKind::Ground,
            level: None,
            point: None,
            path: Vec::new(),
            brush: false,
            radius: 1.0,
            fill: false,
            sculpt: None,
            ground: 0,
            slope: slope::SlopeMode::default(),
            ramp: ramp::Stamp::default(),
        }
    }
}

/// The distance from `p` to the polyline `path`.
fn to_path(p: Vec2, path: &[[f32; 2]]) -> f32 {
    let points: Vec<Vec2> = path.iter().map(|q| Vec2::from_array(*q)).collect();
    match points.as_slice() {
        [] => f32::MAX,
        [only] => p.distance(*only),
        _ => points
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                p.distance(a + ab * t)
            })
            .fold(f32::MAX, f32::min),
    }
}

/// Whether `p` lies inside the polygon `path`.
fn inside(p: Vec2, path: &[[f32; 2]]) -> bool {
    let mut odd = false;
    let n = path.len();
    for i in 0..n {
        let (a, b) = (path[i], path[(i + n - 1) % n]);
        if (a[1] > p.y) != (b[1] > p.y) && p.x < (b[0] - a[0]) * (p.y - a[1]) / (b[1] - a[1]) + a[0]
        {
            odd = !odd;
        }
    }
    odd
}

/// The centre of block (`x`, `z`) in world cells.
fn centre(x: i32, z: i32) -> Vec2 {
    let halo = MAP_HALO as f32;
    Vec2::new(x as f32 + 0.5 - halo, z as f32 + 0.5 - halo)
}

/// The blocks an op works on: its box, or those within its brush of its stroke.
pub fn footprint(blocks: &Blocks, op: &BlockOp) -> Vec<(i32, i32)> {
    // An outline filled: every column whose centre is inside it.
    if op.fill && op.path.len() >= 3 && !op.tool.cellwise() {
        let (lo, hi) = op.path.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
        );
        let (x0, z0) = blocks.column_at(lo.x, lo.y);
        let (x1, z1) = blocks.column_at(hi.x, hi.y);
        return area((x0, z0), (x1, z1))
            .filter(|&(x, z)| blocks.get(x, z).is_some() && inside(centre(x, z), &op.path))
            .collect();
    }
    if !op.tool.strokes(op.brush) || op.path.is_empty() {
        return area(op.from, op.to).collect();
    }
    let reach = op.radius.max(0.0) + 0.5;
    let path = &op.path;
    let (lo, hi) = path.iter().fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
    );
    let (x0, z0) = blocks.column_at(lo.x - reach, lo.y - reach);
    let (x1, z1) = blocks.column_at(hi.x + reach, hi.y + reach);
    area((x0, z0), (x1, z1))
        .filter(|&(x, z)| blocks.get(x, z).is_some() && to_path(centre(x, z), path) <= reach)
        .collect()
}

/// The cells Cells paints: within its radius of the stroke, or inside the filled outline.
fn cell_footprint(blocks: &Blocks, op: &BlockOp) -> Vec<(i32, i32)> {
    let halo = MAP_HALO as i32;
    let n = blocks.side as i32;
    let reach = op.radius.max(0.5);
    let (lo, hi) = op.path.iter().fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
    );
    if op.path.is_empty() {
        return Vec::new();
    }
    let pad = if op.fill { 0.0 } else { reach + 1.0 };
    let (x0, x1) = ((lo.x - pad).floor() as i32, (hi.x + pad).ceil() as i32);
    let (z0, z1) = ((lo.y - pad).floor() as i32, (hi.y + pad).ceil() as i32);
    let mut out = Vec::new();
    for z in z0..=z1 {
        for x in x0..=x1 {
            let (cx, cz) = (x + halo, z + halo);
            if cx < 0 || cz < 0 || cx >= n || cz >= n {
                continue;
            }
            let p = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
            let hit = if op.fill {
                inside(p, &op.path)
            } else {
                to_path(p, &op.path) <= reach
            };
            if hit {
                out.push((cx, cz));
            }
        }
    }
    out
}

/// The step `op` makes of the session's blocks (none when nothing changes).
pub fn apply(session: &mut Session, op: &BlockOp) -> Option<crate::tabs::Edit> {
    if op.tool == BlockTool::Ground {
        return paint_ground(session, op);
    }
    if matches!(op.tool, BlockTool::Walls | BlockTool::Grass) {
        return paint_cells(session, op);
    }
    let blocks = blocks_of(session)?;
    let start = blocks.at(op.from.0, op.from.1);
    let reverse = op.reverse;
    let label = match op.tool {
        BlockTool::Raise if reverse => "Lower blocks",
        BlockTool::Raise => "Raise blocks",
        BlockTool::Level => "Level blocks",
        BlockTool::Paint => "Paint blocks",
        BlockTool::Ramp if reverse => "Remove a ramp",
        BlockTool::Ramp => "Ramp",
        BlockTool::Cut => "Cut a block",
        BlockTool::Cells if reverse => "Paint cells ground",
        BlockTool::Cells => "Paint cells",
        BlockTool::Place
        | BlockTool::Select
        | BlockTool::Lights
        | BlockTool::Ground
        | BlockTool::Walls
        | BlockTool::Grass
        | BlockTool::Detail
        | BlockTool::Scatter
        | BlockTool::Patch
        | BlockTool::Outline
        | BlockTool::River
        | BlockTool::Hill => {
            return None;
        }
        BlockTool::Round if reverse => "Uncut corners",
        BlockTool::Round => "Round corners",
        BlockTool::Slope if reverse => "Level a hill",
        BlockTool::Slope => "Slope",
        BlockTool::Shape => match op.sculpt.as_ref().map(|s| s.brush) {
            Some(sculpt::Brush::Lower) => "Lower ground",
            Some(sculpt::Brush::Smooth) => "Smooth ground",
            Some(sculpt::Brush::Flatten) => "Flatten ground",
            Some(sculpt::Brush::Reset) => "Level ground",
            Some(sculpt::Brush::Roughen) => "Roughen ground",
            _ => "Raise ground",
        },
    };
    let current = blocks.clone();
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let symmetry = session.blocks.symmetry;
    commit(session, label, current, |blocks| {
        let twin = (symmetry != Symmetry::None).then(|| symmetry.op(op, size, blocks.side as i32));
        change_mirrored(blocks, op, start, twin.as_ref(), symmetry);
    })
}

/// The ground (Ground), the walls' texture (Walls, D125) or the grass (Grass, D127)
/// painted cell by cell along `op`'s stroke (and its mirror's), as one undo step writing
/// `terrain/walls.grid` or `terrain/grass-cover.grid`.
fn paint_cells(session: &mut Session, op: &BlockOp) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let symmetry = session.blocks.symmetry;
    let mut cells = cell_footprint(&blocks, op);
    if symmetry != Symmetry::None {
        cells.extend(cell_footprint(
            &blocks,
            &symmetry.op(op, size, blocks.side as i32),
        ));
    }
    let root = session.root.clone();
    let map = session.map.as_mut()?;
    let terrain = &mut map.authoring.terrain;
    let span = terrain.span() as usize;
    let value = if op.reverse { 0 } else { op.ground };
    let (grid, file) = match op.tool {
        BlockTool::Walls => (&mut terrain.walls, "walls"),
        _ => (&mut terrain.grass_cover, "grass-cover"),
    };
    let ground = grid.get_or_insert_with(|| canopy_content::map::grid::Grid(vec![0; span * span]));
    if ground.0.len() != span * span {
        ground.0 = vec![0; span * span];
    }
    let mut changed = false;
    for (x, z) in cells {
        let i = z as usize * span + x as usize;
        if let Some(c) = ground.0.get_mut(i)
            && *c != value
        {
            *c = value;
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    let bytes = ground.0.clone();
    session.own = true;
    session.stale = true;
    let label = match (op.tool, op.reverse) {
        (BlockTool::Walls, true) => "Walls back to the biome's",
        (BlockTool::Walls, false) => "Paint walls",
        (_, true) => "Clear grass",
        (_, false) => "Paint grass",
    };
    Some(step(
        session,
        label,
        vec![Command::Grid {
            document: format!("{root}/terrain/{file}.grid"),
            element: Sample::U8,
            width: span as u32,
            height: span as u32,
            bytes,
        }],
    ))
}

/// The Ground brush (D188): paints the chosen layer's weight (`op.ground`, the biome's
/// layer index) over the paint's samples within the stroke's radius (or inside its filled
/// outline), by the brush's strength and falloff (`op.sculpt`); the other layers give way
/// by as much. Shift (`op.reverse`), or the base layer, takes every layer back towards the
/// base. Writes `terrain/paint.grid`.
fn paint_ground(session: &mut Session, op: &BlockOp) -> Option<crate::tabs::Edit> {
    use canopy_content::map::paint::{PAINT_PER_CELL, Paint};
    let blocks = blocks_of(session)?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let symmetry = session.blocks.symmetry;
    let mut ops = vec![op.clone()];
    if symmetry != Symmetry::None {
        ops.push(symmetry.op(op, size, blocks.side as i32));
    }
    let brush = op.sculpt.clone().unwrap_or_default();
    let (strength, falloff, noise) = (brush.strength.clamp(0.0, 1.0), brush.falloff, brush.noise);
    let reach = op.radius.max(0.25);
    let root = session.root.clone();
    let map = session.map.as_mut()?;
    let terrain = &mut map.authoring.terrain;
    let mut paint = terrain
        .weights
        .as_ref()
        .and_then(|g| Paint::decode(g, terrain.size).ok())
        .unwrap_or_else(|| Paint::empty(terrain.size, 0));
    let side = paint.side;
    let layer = usize::from(op.ground);
    let erase = op.reverse || layer == 0;
    if !erase {
        paint.ensure(layer);
    }
    // The samples within reach of any stroke, each with the brush's strongest weight there.
    let per = PAINT_PER_CELL as f32;
    let halo = MAP_HALO as f32;
    let mut touched: std::collections::BTreeMap<usize, f32> = std::collections::BTreeMap::new();
    for o in &ops {
        if o.path.is_empty() {
            continue;
        }
        let (lo, hi) = o.path.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
        );
        let pad = if o.fill { 0.0 } else { reach };
        let index = |v: f32| ((v + halo) * per).floor() as i64;
        let (i0, i1) = (
            index(lo.x - pad).max(0),
            (index(hi.x + pad) + 1).min(side as i64 - 1),
        );
        let (j0, j1) = (
            index(lo.y - pad).max(0),
            (index(hi.y + pad) + 1).min(side as i64 - 1),
        );
        for j in j0..=j1 {
            for i in i0..=i1 {
                let at = Vec2::from_array(Paint::at(i as usize, j as usize));
                let w = if o.fill {
                    if inside(at, &o.path) { 1.0 } else { 0.0 }
                } else {
                    sculpt::weight(to_path(at, &o.path), reach, falloff)
                        * sculpt::speckle(at, noise)
                } * strength;
                if w > 0.0 {
                    let k = j as usize * side + i as usize;
                    let e = touched.entry(k).or_insert(0.0);
                    *e = e.max(w);
                }
            }
        }
    }
    let before = paint.layers.clone();
    for (&k, &t) in &touched {
        for (c, slice) in paint.layers.iter_mut().enumerate() {
            let v = f32::from(slice[k]);
            slice[k] = if !erase && c + 1 == layer {
                (v + (255.0 - v) * t).round() as u8
            } else {
                (v * (1.0 - t)).round() as u8
            };
        }
    }
    if paint.layers == before {
        return None;
    }
    let grid = paint.encode();
    let rows = Paint::rows(&grid, terrain.size);
    terrain.weights = (!grid.0.is_empty()).then(|| grid.clone());
    session.own = true;
    session.stale = true;
    let label = if erase {
        "Ground back to the base"
    } else {
        "Paint the ground"
    };
    let document = format!("{root}/terrain/paint.grid");
    let command = if grid.0.is_empty() {
        Command::Delete { document }
    } else {
        Command::Grid {
            document,
            element: Sample::U8,
            width: side as u32,
            height: rows,
            bytes: grid.0,
        }
    };
    Some(step(session, label, vec![command]))
}

/// `op`, then its mirror `twin`: a column both reach is raised or lowered once (a plateau
/// raised across the mirror line is one level high, not two); the other tools set what
/// they set, so doing them twice is the same.
fn change_mirrored(
    blocks: &mut Blocks,
    op: &BlockOp,
    start: Block,
    twin: Option<&BlockOp>,
    symmetry: Symmetry,
) {
    // A ramp and its twin are checked together, then laid.
    if op.tool == BlockTool::Ramp {
        let side = blocks.side as i32;
        let size = (side as u32).saturating_sub(2 * MAP_HALO);
        let symmetry = if twin.is_some() {
            symmetry
        } else {
            Symmetry::None
        };
        ramp::stamp(blocks, op, symmetry, size);
        return;
    }
    // A stroke and its mirror sculpt as one (a corner both reach changes once).
    if op.tool == BlockTool::Shape {
        if let Some(brush) = &op.sculpt {
            let mut paths: Vec<&[[f32; 2]]> = vec![&op.path];
            if let Some(twin) = twin {
                paths.push(&twin.path);
            }
            // Roughen's bumps differ stroke by stroke, the same while one is drawn.
            let mut brush = brush.clone();
            if let Some(p) = op.path.first() {
                brush.seed ^= (u64::from(p[0].to_bits()) << 32) | u64::from(p[1].to_bits());
            }
            sculpt::stroke(blocks, &paths, op.radius, &brush, symmetry);
        }
        return;
    }
    let first: std::collections::BTreeSet<(i32, i32)> = match twin {
        Some(_) if op.tool == BlockTool::Raise => footprint(blocks, op).into_iter().collect(),
        _ => Default::default(),
    };
    change(blocks, op, start);
    let Some(twin) = twin else {
        return;
    };
    let start = blocks.at(twin.from.0, twin.from.1);
    if first.is_empty() {
        change(blocks, twin, start);
        return;
    }
    let reverse = twin.reverse;
    for (x, z) in footprint(blocks, twin) {
        if first.contains(&(x, z)) {
            continue;
        }
        if let Some(mut b) = blocks.get(x, z) {
            b.level = if reverse {
                b.level.saturating_sub(1)
            } else {
                (b.level + 1).min(MAX_LEVEL)
            };
            blocks.set(x, z, b);
        }
    }
}

/// What `op` does to `blocks`; `start` is the block its drag began on.
fn change(blocks: &mut Blocks, op: &BlockOp, start: Block) {
    let reverse = op.reverse;
    let columns = footprint(blocks, op);
    match op.tool {
        BlockTool::Raise => {
            for &(x, z) in &columns {
                if let Some(mut b) = blocks.get(x, z) {
                    b.level = if reverse {
                        b.level.saturating_sub(1)
                    } else {
                        (b.level + 1).min(MAX_LEVEL)
                    };
                    blocks.set(x, z, b);
                }
            }
        }
        BlockTool::Level => {
            let level = op.level.unwrap_or(start.level).min(MAX_LEVEL);
            for &(x, z) in &columns {
                if let Some(mut b) = blocks.get(x, z) {
                    b.level = level;
                    blocks.set(x, z, b);
                }
            }
        }
        BlockTool::Paint => {
            for &(x, z) in &columns {
                if let Some(mut b) = blocks.get(x, z) {
                    b.kind = op.kind;
                    blocks.set(x, z, b);
                }
            }
        }
        BlockTool::Ramp => {
            ramp::stamp(blocks, op, Symmetry::None, 0);
        }
        BlockTool::Cut => {
            let (x, z) = op.to;
            if let (Some(mut b), Some(p)) = (blocks.get(x, z), op.point) {
                let halo = MAP_HALO as f32;
                let u = p[0] + halo - x as f32;
                let v = p[1] + halo - z as f32;
                let corner = match (u > 0.5, v > 0.5) {
                    (false, false) => Cut::NorthWest,
                    (true, false) => Cut::NorthEast,
                    (true, true) => Cut::SouthEast,
                    (false, true) => Cut::SouthWest,
                };
                b.cut = if reverse || b.cut == corner {
                    Cut::None
                } else {
                    corner
                };
                blocks.set(x, z, b);
            }
        }
        BlockTool::Cells => {
            let kind = if reverse { BlockKind::Ground } else { op.kind };
            for (x, z) in cell_footprint(blocks, op) {
                if let Some(mut b) = blocks.get(x, z) {
                    b.kind = kind;
                    blocks.set(x, z, b);
                }
            }
        }
        BlockTool::Place
        | BlockTool::Select
        | BlockTool::Shape
        | BlockTool::Outline
        | BlockTool::River
        | BlockTool::Hill
        | BlockTool::Lights
        | BlockTool::Ground
        | BlockTool::Walls
        | BlockTool::Grass
        | BlockTool::Detail
        | BlockTool::Scatter
        | BlockTool::Patch => {}
        BlockTool::Round => round(blocks, &columns, reverse),
        BlockTool::Slope => {
            slope::stroke(blocks, op);
        }
    }
}

/// Cuts the turning corners of the plateaus among `columns` at 45° (the importers).
pub(crate) fn round_columns(blocks: &mut Blocks, columns: &[(i32, i32)]) {
    round(blocks, columns, false);
}

/// Cuts the convex corners of `columns` at 45°: a corner where both neighbours beside it
/// are lower (and the one across it no higher), so a plateau's outline rounds off; with
/// `reverse`, takes those cuts away. Ramps and slopes keep their own.
fn round(blocks: &mut Blocks, columns: &[(i32, i32)], reverse: bool) {
    let mut cuts = Vec::new();
    for &(x, z) in columns {
        let Some(b) = blocks.get(x, z) else { continue };
        if b.kind.sloped() {
            continue;
        }
        if reverse {
            cuts.push((x, z, Cut::None));
            continue;
        }
        let lower = |n: Block| {
            n.depth() < b.depth() || (n.level == b.level && n.kind.closed() && !b.kind.closed())
        };
        let corners: Vec<Cut> = [
            ((-1, -1), Cut::NorthWest),
            ((1, -1), Cut::NorthEast),
            ((1, 1), Cut::SouthEast),
            ((-1, 1), Cut::SouthWest),
        ]
        .into_iter()
        .filter(|&((dx, dz), _)| {
            let (a, c, d) = (
                blocks.at(x + dx, z),
                blocks.at(x, z + dz),
                blocks.at(x + dx, z + dz),
            );
            lower(a) && lower(c) && d.level <= b.level
        })
        .map(|(_, cut)| cut)
        .collect();
        // One turning corner: cut it; a block sticking out on two sides keeps its shape.
        if let [cut] = corners.as_slice() {
            cuts.push((x, z, *cut));
        }
    }
    for (x, z, cut) in cuts {
        if let Some(mut b) = blocks.get(x, z) {
            b.cut = cut;
            blocks.set(x, z, b);
        }
    }
}

/// A drag's preview: the terrain before it, its key and the blocks the map shows.
#[derive(Debug, Clone)]
pub struct Preview {
    original: Box<canopy_content::map::TerrainData>,
    key: String,
    applied: Blocks,
}

/// Shows what `op` will do while its drag is under way: the map's grids as they would be,
/// none of it in the documents (the drag's end makes the one undo step).
fn live_preview(session: &mut Session, op: &BlockOp) {
    let key = format!(
        "{:?}{:?}{}{:?}{}",
        op.from,
        op.to,
        op.path.len(),
        op.path.last(),
        op.reverse
    );
    if session
        .blocks
        .preview
        .as_ref()
        .is_some_and(|p| p.key == key)
    {
        return;
    }
    let _span = tracing::info_span!("block_preview").entered();
    let symmetry = session.blocks.symmetry;
    let shown = session.blocks.preview.take();
    let Some(map) = session.map.as_mut() else {
        return;
    };
    let size = map.size;
    let terrain = &mut map.authoring.terrain;
    // The blocks as they were before the drag, changed by the drag as it is now.
    let (original, shown) = match shown {
        Some(p) => (p.original, Some(p.applied)),
        None => (Box::new(terrain.clone()), None),
    };
    let Some(Ok(mut blocks)) = Blocks::of(&original) else {
        // As the terrain before the drag (a shown preview goes).
        if shown.is_some() {
            map.authoring.terrain = *original;
            session.stale = true;
        }
        return;
    };
    let start = blocks.at(op.from.0, op.from.1);
    let twin = (symmetry != Symmetry::None).then(|| symmetry.op(op, size, blocks.side as i32));
    change_mirrored(&mut blocks, op, start, twin.as_ref(), symmetry);
    // The map shows the last preview: only what differs from it is applied again (the same
    // grids as applying the whole map to the terrain before the drag).
    match &shown {
        Some(shown) => blocks.apply_changed(shown, terrain),
        None => blocks.apply(terrain),
    }
    session.blocks.preview = Some(Preview {
        original,
        key,
        applied: blocks,
    });
    session.stale = true;
}

/// Puts back the terrain a preview stood in for, keeping what the preview showed (the
/// terrain and the blocks it applied) for the drag's step.
fn restore_keeping(
    session: &mut Session,
) -> Option<(Box<canopy_content::map::TerrainData>, Blocks)> {
    let preview = session.blocks.preview.take()?;
    let map = session.map.as_mut()?;
    let shown = std::mem::replace(&mut map.authoring.terrain, *preview.original);
    session.stale = true;
    Some((Box::new(shown), preview.applied))
}

/// Puts back the terrain a preview stood in for.
fn restore(session: &mut Session) {
    if let Some(Preview { original, .. }) = session.blocks.preview.take()
        && let Some(map) = session.map.as_mut()
    {
        map.authoring.terrain = *original;
        session.stale = true;
    }
}

/// The rectangle of 4-byte samples where `new` differs from `old`, as a patch.
fn patch(root: &str, file: &str, old: &[u8], new: &[u8], side: u32) -> Option<Command> {
    let (mut x0, mut z0, mut x1, mut z1) = (u32::MAX, u32::MAX, 0, 0);
    for (i, (a, b)) in old.chunks_exact(4).zip(new.chunks_exact(4)).enumerate() {
        if a != b {
            let (x, z) = (i as u32 % side, i as u32 / side);
            x0 = x0.min(x);
            z0 = z0.min(z);
            x1 = x1.max(x);
            z1 = z1.max(z);
        }
    }
    if x0 == u32::MAX {
        return None;
    }
    let (width, height) = (x1 - x0 + 1, z1 - z0 + 1);
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for z in z0..=z1 {
        let at = (z * side + x0) as usize * 4;
        bytes.extend_from_slice(&new[at..at + width as usize * 4]);
    }
    Some(Command::Patch {
        document: format!("{root}/{file}"),
        x: x0,
        z: z0,
        width,
        height,
        bytes,
    })
}

/// The columns of a drag, inclusive.
fn area(a: (i32, i32), b: (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (z0, z1) = (a.1.min(b.1), a.1.max(b.1));
    (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| (x, z)))
}

/// The block view of `session`; `texture` is the scene's last picture.
/// Where the selection stands (world x, z).
/// The selection seen through `view_projection` in `rect`: a gold ring round each, the
/// name of one alone. What is still on the map is returned.
fn selection_rings(
    painter: &egui::Painter,
    session: &Session,
    map: &canopy_content::map::UtcMap,
    view_projection: glam::Mat4,
    rect: Rect,
) -> Vec<(Picked, String)> {
    let gold = Color32::from_rgb(255, 214, 120);
    let single = session.blocks.selection.len() == 1;
    let mut kept = Vec::new();
    for (kind, id) in &session.blocks.selection {
        let Some((x, z)) = selection_at(map, *kind, id) else {
            continue;
        };
        kept.push((*kind, id.clone()));
        // Where it stands: its model's foot (a raised mass's), else the ground.
        let y = match picking::of(picking::boxes(session), *kind, id) {
            Some(b) => b.base().y,
            None => crate::map::tools::ground_at(map, x as f32, z as f32),
        };
        let radius = if matches!(kind, Picked::Start | Picked::Base) {
            12.0
        } else {
            3.0
        };
        let points: Vec<_> = (0..=32)
            .filter_map(|k| {
                let a = k as f32 / 32.0 * std::f32::consts::TAU;
                let p = Vec2::new(x as f32, z as f32) + Vec2::from_angle(a) * radius;
                project(view_projection, rect, Vec3::new(p.x, y + 0.3, p.y))
            })
            .collect();
        painter.add(egui::Shape::line(points, Line::new(2.5, gold)));
        if single
            && let Some(p) = project(
                view_projection,
                rect,
                Vec3::new(x as f32, y + 0.3, z as f32),
            )
        {
            painter.text(
                p + egui::vec2(0.0, -14.0),
                egui::Align2::CENTER_BOTTOM,
                match kind {
                    Picked::Start => format!("start of player {id}"),
                    Picked::Base => match map.base_of(id).and_then(|b| b.player) {
                        Some(p) => format!("main base P{p}"),
                        None => format!("expansion {id}"),
                    },
                    _ => id.clone(),
                },
                egui::FontId::proportional(11.0),
                gold,
            );
        }
    }
    kept
}

/// Something placed on the map, as Select holds it.
type Placed = (Picked, String);

/// What a click of Select through `ray` (meeting the ground at `ground`) picks, and all
/// that lies there in the order clicks take it: a camera's body first, then
/// `picking::candidates`; a click again where the last one landed takes the next of them
/// (`picking::cycled`).
fn click_pick(
    session: &Session,
    ray: &picking::Ray,
    ground: Option<Vec3>,
    screen: picking::Screen,
) -> (Option<Placed>, Vec<Placed>) {
    let mut list = picking::candidates(session, ray, ground, Some(screen));
    if let Some(map) = session.map.as_ref()
        && let Some(id) = cameras::pick(map, screen.view_projection, screen.rect, screen.pointer)
        && !lock::is_locked(map, Picked::Camera, &id)
    {
        let key = (Picked::Camera, id);
        list.retain(|k| *k != key);
        list.insert(0, key);
    }
    let again = session
        .blocks
        .last_click
        .is_some_and(|c| c.distance(screen.pointer) <= picking::AGAIN);
    let picked = picking::cycled(&list, &session.blocks.selection, again);
    (picked, list)
}

fn selection_at(map: &canopy_content::map::UtcMap, picked: Picked, id: &str) -> Option<(f64, f64)> {
    match picked {
        Picked::Base => map.base_of(id).map(|b| (b.x, b.z)),
        Picked::Start => map
            .player_starts
            .iter()
            .find(|s| s.player.to_string() == id)
            .map(|s| (s.x, s.z)),
        Picked::Entity => map
            .entities
            .iter()
            .find(|e| e.id == id)
            .map(|e| (e.position.x, e.position.y)),
        Picked::Object => map
            .authoring
            .objects
            .iter()
            .find(|o| o.id == id)
            .map(|o| (o.x, o.z)),
        Picked::Camera => cameras::find(map, id).map(|(_, c)| (c.x, c.y)),
    }
}

/// Player `player`'s start standing at (`x`, `z`) as the game would have it: its own
/// setup (the first race's for a new start), its main hall's door turned to the middle.
fn start_at(
    map: &canopy_content::map::UtcMap,
    content: &canopy_content::Content,
    player: u8,
    x: f64,
    z: f64,
) -> canopy_content::map::PlayerStart {
    let setups = || {
        content
            .rules
            .races
            .values()
            .filter_map(|r| r.starting_setup.as_ref())
            .chain(std::iter::once(&content.rules.starting_setup))
    };
    let own = map.player_starts.iter().find(|s| s.player == player);
    let setup = own
        .and_then(|own| setups().find(|s| s.id.as_str() == own.setup))
        .or_else(|| setups().next())
        .unwrap_or(&content.rules.starting_setup);
    let rotation = crate::map::tools::facing_middle(content, setup.hall(), x, z, map.size);
    canopy_content::map::PlayerStart {
        player,
        x,
        z,
        rotation: (rotation != 0).then_some(rotation),
        setup: own.map_or_else(|| setup.id.to_string(), |s| s.setup.clone()),
        main_fort: own.map_or_else(
            || format!("start.player.{player}/main-fort"),
            |s| s.main_fort.clone(),
        ),
        team: None,
    }
}

/// The command that turns start `i` (now `current`) to `rotation`, if it changes.
fn turn_start(
    map_doc: &str,
    i: usize,
    current: &serde_json::Value,
    rotation: Option<u32>,
) -> Option<Command> {
    let now = current["rotation"].as_u64().map(|r| r as u32);
    if now.unwrap_or(0) == rotation.unwrap_or(0) {
        return None;
    }
    let pointer = format!("/playerStarts/{i}/rotation");
    Some(match rotation {
        Some(r) => Command::Set {
            document: map_doc.to_string(),
            pointer,
            value: r.into(),
            at: None,
        },
        None => Command::Remove {
            document: map_doc.to_string(),
            pointer,
        },
    })
}

/// The commands that move the selection by whole cells (so placements stay on their cell
/// centres): a start; a camp member with its whole camp and its home; an amber crystal
/// with the rest of its site; a prop.
fn move_selection(
    session: &Session,
    content: Option<&canopy_content::Content>,
    docs: &crate::map::view::Docs,
    picked: Picked,
    id: &str,
    delta: (f64, f64),
) -> Vec<Command> {
    // Snapped by the caller (`snapped_delta`); kept to the millimetre.
    let mm = |v: f64| (v * 1000.0).round() / 1000.0;
    let (dx, dz) = (mm(delta.0), mm(delta.1));
    if dx == 0.0 && dz == 0.0 {
        return Vec::new();
    }
    let map_doc = session.path("map.json");
    let set = |document: &str, pointer: String, value: serde_json::Value| Command::Set {
        document: document.to_string(),
        pointer,
        value,
        at: None,
    };
    let f = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0);
    let mut out = Vec::new();
    match picked {
        Picked::Base => out.extend(bases::shift(session, docs, id, (dx, dz))),
        Picked::Start => {
            let starts = docs.map["playerStarts"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if let Some((i, s)) = starts
                .iter()
                .enumerate()
                .find(|(_, s)| s["player"].as_u64().map(|p| p.to_string()).as_deref() == Some(id))
            {
                out.push(set(
                    &map_doc,
                    format!("/playerStarts/{i}/x"),
                    (f(&s["x"]) + dx).into(),
                ));
                out.push(set(
                    &map_doc,
                    format!("/playerStarts/{i}/z"),
                    (f(&s["z"]) + dz).into(),
                ));
                // Its hall's door turns to the middle from where it lands.
                if let (Some(content), Some(map), Some(player)) =
                    (content, session.map.as_ref(), s["player"].as_u64())
                {
                    let start =
                        start_at(map, content, player as u8, f(&s["x"]) + dx, f(&s["z"]) + dz);
                    out.extend(turn_start(&map_doc, i, s, start.rotation));
                }
            }
        }
        Picked::Entity => {
            let camps = docs.map["camps"].as_array().cloned().unwrap_or_default();
            let camp = camps.iter().position(|c| {
                c["members"]
                    .as_array()
                    .is_some_and(|m| m.iter().any(|v| v == id))
            });
            // A site's crystals share their id up to the last dot (mine.3.0, mine.3.1…).
            let site = id
                .starts_with("mine.")
                .then(|| id.rsplit_once('.').map(|(head, _)| format!("{head}.")))
                .flatten();
            let together = |e: &serde_json::Value| {
                let eid = e["id"].as_str().unwrap_or_default();
                match (camp, &site) {
                    (Some(c), _) => camps[c]["members"]
                        .as_array()
                        .is_some_and(|m| m.iter().any(|v| v == eid)),
                    (None, Some(site)) => eid.starts_with(site.as_str()),
                    (None, None) => eid == id,
                }
            };
            for (i, e) in docs.map["entities"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                if together(e) {
                    let p = &e["position"];
                    out.push(set(
                        &map_doc,
                        format!("/entities/{i}/position"),
                        serde_json::json!({"x": f(&p["x"]) + dx, "y": f(&p["y"]) + dz}),
                    ));
                }
            }
            if let Some(c) = camp {
                let home = &camps[c]["home"];
                out.push(set(
                    &map_doc,
                    format!("/camps/{c}/home"),
                    serde_json::json!({"x": f(&home["x"]) + dx, "y": f(&home["y"]) + dz}),
                ));
            }
        }
        Picked::Camera => out.extend(cameras::shift(session, docs, id, (dx, dz))),
        Picked::Object => {
            if let Some((i, o)) = docs.scenery["objects"]
                .as_array()
                .and_then(|o| o.iter().enumerate().find(|(_, o)| o["id"] == id))
            {
                let doc = session.path("scenery.json");
                out.push(set(
                    &doc,
                    format!("/objects/{i}/x"),
                    (f(&o["x"]) + dx).into(),
                ));
                out.push(set(
                    &doc,
                    format!("/objects/{i}/z"),
                    (f(&o["z"]) + dz).into(),
                ));
                // Moved by hand, it leaves its patch (D169).
                out.extend(patch::detach(&doc, i, o));
            }
        }
    }
    out
}

/// Everything placed on the map, with where it stands: starts, entities and scenery.
fn placed(map: &canopy_content::map::UtcMap) -> Vec<(Picked, String, f64, f64)> {
    // A base is one thing (D167): its start and its fruit are not picked apart.
    let based = |player: u8| map.bases.iter().any(|b| b.player == Some(player));
    let mut out: Vec<(Picked, String, f64, f64)> = map
        .bases
        .iter()
        .map(|b| (Picked::Base, b.id.clone(), b.x, b.z))
        .collect();
    out.extend(
        map.player_starts
            .iter()
            .filter(|s| !based(s.player))
            .map(|s| (Picked::Start, s.player.to_string(), s.x, s.z)),
    );
    out.extend(
        map.entities
            .iter()
            .filter(|e| map.base_of(&e.id).is_none())
            .map(|e| (Picked::Entity, e.id.clone(), e.position.x, e.position.y)),
    );
    out.extend(
        map.authoring
            .objects
            .iter()
            .map(|o| (Picked::Object, o.id.clone(), o.x, o.z)),
    );
    out.extend(
        cameras::of(map)
            .iter()
            .map(|c| (Picked::Camera, c.id.clone(), c.x, c.y)),
    );
    out
}

/// A drag of the selection by `delta`, snapped: by the building lattice (2 cells) when a
/// building, a start or a node moves, so they stay on it; by whole metres when a unit or
/// camp moves (cell centres), or when Place snaps; otherwise as it is.
fn snapped_delta(
    session: &Session,
    content: Option<&canopy_content::Content>,
    delta: (f64, f64),
) -> (f64, f64) {
    let step = if lattice(session, content) {
        2.0
    } else if !session.blocks.free || on_cells(session) {
        1.0
    } else {
        return delta;
    };
    (
        (delta.0 / step).round() * step,
        (delta.1 / step).round() * step,
    )
}

/// Whether the selection holds a building, a start or a node: it moves by whole blocks,
/// to stay on the building lattice.
fn lattice(session: &Session, content: Option<&canopy_content::Content>) -> bool {
    session
        .blocks
        .selection
        .iter()
        .any(|(kind, id)| match kind {
            Picked::Start | Picked::Base => true,
            Picked::Entity => session
                .map
                .as_ref()
                .and_then(|m| m.entities.iter().find(|e| &e.id == id))
                .and_then(|e| content?.definition(e.definition.as_str()))
                .is_some_and(|d| d.kind == canopy_content::game::Kind::Building),
            Picked::Object | Picked::Camera => false,
        })
}

/// Whether the selection holds a unit, an item or a camp's member: it moves by whole
/// metres, to stay on cell centres.
fn on_cells(session: &Session) -> bool {
    session
        .blocks
        .selection
        .iter()
        .any(|(kind, _)| *kind == Picked::Entity)
}

/// What a move of the selection carries along: every selected thing, a camp member's
/// whole camp, an old amber site's every node; each with where it stands.
fn carried(session: &Session) -> Vec<(Picked, String, f64, f64)> {
    let Some(map) = session.map.as_ref() else {
        return Vec::new();
    };
    let selected = &session.blocks.selection;
    let mut ids: std::collections::BTreeSet<String> = selected
        .iter()
        .filter(|(k, _)| *k == Picked::Entity)
        .map(|(_, id)| id.clone())
        .collect();
    for camp in &map.camps {
        if camp.members.iter().any(|m| ids.contains(m)) {
            ids.extend(camp.members.iter().cloned());
        }
    }
    let sites: Vec<String> = ids
        .iter()
        .filter(|id| id.starts_with("mine."))
        .filter_map(|id| id.rsplit_once('.').map(|(head, _)| format!("{head}.")))
        .collect();
    placed(map)
        .into_iter()
        .filter(|(kind, id, _, _)| match kind {
            Picked::Entity => ids.contains(id) || sites.iter().any(|s| id.starts_with(s)),
            other => selected.contains(&(*other, id.clone())),
        })
        .collect()
}

/// The simulation's view of the map's terrain, made again when the map changes.
fn sim_terrain(
    session: &mut Session,
    content: &canopy_content::Content,
) -> Option<std::sync::Arc<canopy_sim::terrain::Terrain>> {
    if let Some((at, terrain)) = &session.sim_terrain
        && *at == session.loaded_at
    {
        return Some(terrain.clone());
    }
    let map = session.map.as_ref()?;
    let terrain = std::sync::Arc::new(canopy_sim::terrain::Terrain::compile(map, content).ok()?);
    session.sim_terrain = Some((session.loaded_at, terrain.clone()));
    Some(terrain)
}

/// The cells taken by buildings and starts (a start: its every fort and worker
/// formation), but for those in `ignore`.
fn taken_cells(
    map: &canopy_content::map::UtcMap,
    content: &canopy_content::Content,
    terrain: &canopy_sim::terrain::Terrain,
    ignore: &[(Picked, String)],
) -> Vec<(String, canopy_sim::terrain::CellBounds)> {
    use canopy_sim::terrain::footprint::{Extent, footprint_cells};
    let skip = |kind: Picked, id: &str| ignore.iter().any(|(k, i)| *k == kind && i == id);
    let mut out = Vec::new();
    for e in &map.entities {
        if skip(Picked::Entity, &e.id) {
            continue;
        }
        if let Some(d) = content.definition(e.definition.as_str())
            && d.kind == canopy_content::game::Kind::Building
        {
            let cells = footprint_cells(
                e.position.x,
                e.position.y,
                Extent::of(d.footprint.as_ref()),
                e.rotation,
            );
            out.push((d.name.clone(), cells));
        }
    }
    for s in &map.player_starts {
        if skip(Picked::Start, &s.player.to_string()) {
            continue;
        }
        if let Some(cells) = canopy_sim::mapcheck::start_area(map, content, terrain, s) {
            out.push((format!("start {}", s.player), cells));
        }
    }
    out
}

/// Why `placing` may not stand at `land` as the game would check it (for a start, the
/// start's rules and room from the other starts; for a unit or building, open ground in
/// the playable area, a building's flat foundation clear of other buildings and starts),
/// ignoring what is in `ignore` (what a drag moves).
fn problem(
    map: &canopy_content::map::UtcMap,
    content: &canopy_content::Content,
    terrain: &canopy_sim::terrain::Terrain,
    placing: &Placing,
    land: &Landing,
    ignore: &[(Picked, String)],
) -> Option<String> {
    use canopy_sim::terrain::footprint::{Extent, footprint_cells};
    let overlap = |cells: canopy_sim::terrain::CellBounds| {
        taken_cells(map, content, terrain, ignore)
            .into_iter()
            .find(|(_, other)| {
                cells.min_x <= other.max_x
                    && other.min_x <= cells.max_x
                    && cells.min_y <= other.max_y
                    && other.min_y <= cells.max_y
            })
            .map(|(name, _)| format!("Overlaps {name}"))
    };
    let definition = match placing {
        Placing::Definition(id) => content.definition(id),
        // Bases are checked whole (`bases::problem`).
        Placing::MainBase(_) | Placing::Expansion => return None,
        Placing::Camp(_) => content
            .definitions
            .iter()
            .find(|d| d.behaviors.camp_defense.is_some()),
        Placing::Scenery(_) | Placing::Camera => return None,
    }?;
    if let Some(error) =
        canopy_sim::mapcheck::site_problem(map, terrain, definition, land.x, land.z, land.rotation)
    {
        return Some(error);
    }
    if definition.kind == canopy_content::game::Kind::Building {
        let cells = footprint_cells(
            land.x,
            land.z,
            Extent::of(definition.footprint.as_ref()),
            land.rotation,
        );
        return overlap(cells);
    }
    None
}

/// Whether the selection may move by `delta` (already snapped): every start, building
/// and unit it carries must stand where it lands, by [`problem`]'s rules, clear of what
/// does not move.
fn move_fits(
    session: &Session,
    content: &canopy_content::Content,
    terrain: Option<&canopy_sim::terrain::Terrain>,
    delta: (f64, f64),
) -> Result<(), String> {
    let (Some(map), Some(terrain)) = (session.map.as_ref(), terrain) else {
        return Ok(());
    };
    let items = carried(session);
    let ignore: Vec<(Picked, String)> =
        items.iter().map(|(k, id, _, _)| (*k, id.clone())).collect();
    for (kind, id, x, z) in &items {
        if *kind == Picked::Base {
            let Some(mut base) = map.base_of(id).cloned() else {
                continue;
            };
            base.x += delta.0;
            base.z += delta.1;
            if let Some(why) = bases::problem(map, content, terrain, &base) {
                return Err(why);
            }
            continue;
        }
        let (placing, rotation) = match kind {
            Picked::Base | Picked::Start => continue,
            Picked::Entity => match map.entities.iter().find(|e| &e.id == id) {
                Some(e) => (Placing::Definition(e.definition.to_string()), e.rotation),
                None => continue,
            },
            Picked::Object | Picked::Camera => continue,
        };
        let land = Landing {
            x: x + delta.0,
            z: z + delta.1,
            footprint: None,
            rotation,
        };
        if let Some(why) = problem(map, content, terrain, &placing, &land, &ignore) {
            return Err(why);
        }
    }
    Ok(())
}

/// Why something may not stand where the pointer is: a label beside the pointer.
fn reason(painter: &egui::Painter, at: egui::Pos2, why: &str) {
    let galley = painter.layout_no_wrap(
        why.to_string(),
        egui::FontId::proportional(12.0),
        Color32::from_rgb(255, 150, 140),
    );
    let place = at + egui::vec2(18.0, 16.0);
    let back = Rect::from_min_size(place, galley.size()).expand2(egui::vec2(7.0, 4.0));
    painter.rect(
        back,
        5,
        Color32::from_black_alpha(200),
        Line::new(1.0, Color32::from_rgb(200, 70, 60)),
        egui::StrokeKind::Inside,
    );
    painter.galley(place, galley, Color32::WHITE);
}

/// What `placing` puts down, as a ghost: its model and scale.
pub fn ghost_look(content: &canopy_content::Content, placing: &Placing) -> Option<(String, f64)> {
    match placing {
        Placing::Definition(id) => crate::map::look_of(content, id),
        Placing::Expansion => canopy_content::map::bases::fruit_kinds(content)
            .first()
            .and_then(|d| crate::map::look_of(content, d.id.as_str())),
        Placing::MainBase(_) => {
            let setup = content
                .rules
                .races
                .values()
                .filter_map(|r| r.starting_setup.as_ref())
                .next()
                .unwrap_or(&content.rules.starting_setup);
            crate::map::look_of(content, setup.hall())
        }
        Placing::Camp(_) | Placing::Scenery(_) | Placing::Camera => None,
    }
}

/// The commands that move the whole selection by `delta` (already snapped): each camp
/// and each old amber site once, however many of its members are selected.
fn move_all(
    session: &Session,
    content: Option<&canopy_content::Content>,
    docs: &crate::map::view::Docs,
    delta: (f64, f64),
) -> Vec<Command> {
    let camps = docs.map["camps"].as_array().cloned().unwrap_or_default();
    let group = |id: &str| -> String {
        if let Some(c) = camps.iter().position(|c| {
            c["members"]
                .as_array()
                .is_some_and(|m| m.iter().any(|v| v == id))
        }) {
            return format!("camp {c}");
        }
        if id.starts_with("mine.")
            && let Some((head, _)) = id.rsplit_once('.')
        {
            return head.to_string();
        }
        id.to_string()
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for (kind, id) in &session.blocks.selection {
        let key = match kind {
            Picked::Entity => format!("e {}", group(id)),
            Picked::Start => format!("s {id}"),
            Picked::Base => format!("b {id}"),
            Picked::Object => format!("o {id}"),
            Picked::Camera => format!("c {id}"),
        };
        if seen.insert(key) {
            out.extend(move_selection(session, content, docs, *kind, id, delta));
        }
    }
    out
}

/// A building's centre on the 2-cell building lattice (its edges at -0.5 + 2k), for a
/// footprint `width` × `depth` cells.
fn on_lattice(x: f64, z: f64, width: u32, depth: u32) -> (f64, f64) {
    let snap = |v: f64, size: u32| {
        let offset = f64::from(size) / 2.0 - 0.5;
        ((v - offset) / 2.0).round() * 2.0 + offset
    };
    (snap(x, width), snap(z, depth))
}

/// Where a placement lands (the simulation's rules: a building's footprint edges on the
/// 4-cell building lattice, units and resources on cell centres), and the footprint to
/// show there. Scenery and cameras land on whole metres, or anywhere when `free`.
pub struct Landing {
    pub x: f64,
    pub z: f64,
    /// Width and depth in cells, for what has a footprint.
    pub footprint: Option<(u32, u32)>,
    /// Degrees (a building's quarter turns).
    pub rotation: f64,
}

fn landing(
    content: &canopy_content::Content,
    placing: &Placing,
    at: [f32; 2],
    free: bool,
) -> Landing {
    let (x, z) = (f64::from(at[0]), f64::from(at[1]));
    // Units and camps on a cell's centre; scenery and cameras on whole metres, or anywhere.
    let cell = |v: f64| v.round();
    let anywhere = |v: f64| if free { v } else { v.round() };
    let point = |x: f64, z: f64| Landing {
        x,
        z,
        footprint: None,
        rotation: 0.0,
    };
    let building = |d: &canopy_content::game::Definition| {
        let (w, h) = d.footprint.as_ref().map_or((2, 2), |f| (f.width, f.depth));
        let (x, z) = on_lattice(x, z, w, h);
        Landing {
            x,
            z,
            footprint: Some((w, h)),
            rotation: 0.0,
        }
    };
    match placing {
        Placing::Definition(id) => match content.definition(id) {
            Some(d) if d.kind == canopy_content::game::Kind::Building => building(d),
            _ => point(cell(x), cell(z)),
        },
        Placing::MainBase(_) | Placing::Expansion => {
            let (x, z) = canopy_content::map::bases::snap(x, z);
            let setup = content
                .rules
                .races
                .values()
                .filter_map(|r| r.starting_setup.as_ref())
                .next()
                .unwrap_or(&content.rules.starting_setup);
            Landing {
                x,
                z,
                footprint: content
                    .definition(setup.hall())
                    .and_then(|d| d.footprint.as_ref())
                    .map(|f| (f.width, f.depth)),
                rotation: 0.0,
            }
        }
        Placing::Camp(_) => point(cell(x), cell(z)),
        Placing::Scenery(_) | Placing::Camera => point(anywhere(x), anywhere(z)),
    }
}

/// The base Place of `placing` puts with its hall spot at (`x`, `z`) (D167): the
/// session's turn and fruit kind, the biome's first base decal.
fn base_of_placing(
    session: &Session,
    content: &canopy_content::Content,
    placing: &Placing,
    x: f64,
    z: f64,
) -> Result<canopy_content::map::bases::Base, String> {
    use canopy_content::map::bases::BaseKind;
    let map = session.map.as_ref().ok_or("the map is not loaded")?;
    let (kind, player) = match placing {
        Placing::MainBase(n) => (BaseKind::Main, Some(*n)),
        _ => (BaseKind::Expansion, None),
    };
    let sets = detail::sets(session)
        .map(|s| s.light.biome.details.clone())
        .unwrap_or_default();
    bases::build(
        map,
        content,
        &bases::Spec {
            kind,
            player,
            x,
            z,
            turn: session.tools.turn,
            fruit: session.tools.fruit.clone(),
            nectar: None,
            decal: None,
        },
        &sets,
    )
}

/// Places what Place puts down at `at`, owned by player `owner` (0: no one) when it can
/// be: a unit or building, a camp, a player's start (moved when it is there already), one
/// amber node, or a piece of scenery. In blocks nothing needs a pad: the blocks are the
/// ground.
fn place(
    session: &mut Session,
    content: &canopy_content::Content,
    docs: &crate::map::view::Docs,
    placing: &Placing,
    owner: u8,
    at: [f32; 2],
) -> Option<crate::tabs::Edit> {
    use crate::map::tools::Placement;
    use serde_json::json;
    let land = landing(content, placing, at, session.blocks.free);
    let (x, z) = (land.x, land.z);
    session.map.as_ref()?;
    let map_doc = session.path("map.json");
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    let entities = list(&docs.map["entities"]);
    let fresh = |prefix: &str, taken: Vec<String>| {
        let n = (1..)
            .find(|n| !taken.iter().any(|t| t == &format!("{prefix}{n}")))
            .unwrap_or(1);
        format!("{prefix}{n}")
    };
    let entity_ids: Vec<String> = entities
        .iter()
        .filter_map(|e| e["id"].as_str().map(str::to_string))
        .collect();
    let insert_entity = |value: serde_json::Value| Command::Insert {
        document: map_doc.clone(),
        pointer: "/entities".into(),
        index: entities.len(),
        value,
    };
    match placing {
        Placing::Camera => match cameras::place(session, docs, x, z) {
            Ok(edit) => Some(edit),
            Err(why) => {
                session.error = Some(why);
                None
            }
        },
        Placing::Camp(camp) => {
            session.tools.tier = camp.tier;
            session.tools.camp = Some(camp.clone());
            let mut edit = crate::map::view::place(session, content, docs, Placement::Camp, x, z)
                .ok()
                .flatten()?;
            edit.commands.retain(
                |c| !matches!(c, Command::Patch { document, .. } if document.ends_with("heights.grid")),
            );
            Some(edit)
        }
        Placing::MainBase(_) | Placing::Expansion => {
            let base = match base_of_placing(session, content, placing, x, z) {
                Ok(base) => base,
                Err(why) => {
                    session.error = Some(why);
                    return None;
                }
            };
            let label = match base.player {
                Some(p) => format!("Place main base P{p}"),
                None => "Place an expansion".into(),
            };
            Some(bases::put(session, docs, &base, &label))
        }
        Placing::Definition(id) => {
            let definition = content.definition(id)?;
            let neutral = session
                .blocks
                .catalog
                .find(placing)
                .is_none_or(|e| e.neutral);
            let owner = if neutral || owner == 0 {
                "none".to_string()
            } else {
                format!("player.{owner}")
            };
            let building = definition.kind == canopy_content::game::Kind::Building;
            let short = id.rsplit('.').next().unwrap_or(id);
            let mut entity = json!({
                "definition": id,
                "id": fresh(&format!("{short}."), entity_ids),
                "owner": owner,
                "position": {"x": x, "y": z},
                "rotation": 0.0,
            });
            if building {
                entity["initialState"] = json!({"construction": "complete"});
            }
            Some(step(
                session,
                &format!("Place {}", definition.name),
                vec![insert_entity(entity)],
            ))
        }
        Placing::Scenery(id) => {
            let objects = list(&docs.scenery["objects"]);
            let short = id.rsplit('.').next().unwrap_or(id);
            let taken = objects
                .iter()
                .filter_map(|o| o["id"].as_str().map(str::to_string))
                .collect();
            // A turn picked by the place, so a row of the same piece does not repeat.
            let yaw = ((x * 12.9898 + z * 78.233).sin() * 43758.545).fract().abs()
                * std::f64::consts::TAU;
            let object = json!({
                "id": fresh(&format!("{short}."), taken),
                "asset": id,
                "x": x,
                "z": z,
                "yaw": yaw,
            });
            Some(step(
                session,
                "Place scenery",
                vec![Command::Insert {
                    document: session.path("scenery.json"),
                    pointer: "/objects".into(),
                    index: objects.len(),
                    value: object,
                }],
            ))
        }
    }
}

/// The block view of `session`; `texture` is the scene's last picture.
/// The arrow keys nudge Select's selection as seen on screen (Left and Right across the
/// view, Up away from the viewer, each along the world axis nearest that way): a metre a
/// press, four with Shift (buildings, starts and nodes always 2 cells, the building
/// lattice), by the
/// drag's rules: refused, with the reason, where something may not stand. With Alt, Up
/// and Down raise and lower the selected scenery instead (`lift_selection`). Presses in a
/// row on one selection fold into one undo step.
#[allow(clippy::too_many_arguments)]
fn nudge(
    ui: &Ui,
    response: &egui::Response,
    input: &egui::InputState,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&crate::map::view::Docs>,
    terrain: Option<&canopy_sim::terrain::Terrain>,
    edits: &mut Vec<crate::tabs::Edit>,
) {
    // Not while a widget has the keyboard (a field typed in, a focused button the arrows
    // walk egui's focus from).
    let typing = ui.ctx().egui_wants_keyboard_input();
    if !response.hovered() || typing || input.modifiers.command {
        return;
    }
    let Some(docs) = docs else {
        return;
    };
    // Screen right on the ground is (cos, -sin) of the camera's yaw, away (-sin, -cos).
    let (s, c) = session.camera.yaw.sin_cos();
    let (right, away) = (Vec2::new(c, -s), Vec2::new(-s, -c));
    let Some((key, way)) = [
        (egui::Key::ArrowLeft, -right),
        (egui::Key::ArrowRight, right),
        (egui::Key::ArrowUp, away),
        (egui::Key::ArrowDown, -away),
    ]
    .into_iter()
    .find(|(key, _)| input.key_pressed(*key)) else {
        return;
    };
    // The key's own modifiers: Shift (or Alt) held as it went down.
    let held = |m: fn(&egui::Modifiers) -> bool| {
        m(&input.modifiers)
            || input.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. }
                    if *k == key && m(modifiers))
            })
    };
    let shift = held(|m| m.shift);
    if held(|m| m.alt) {
        let up = match key {
            egui::Key::ArrowUp => 1.0,
            egui::Key::ArrowDown => -1.0,
            _ => return,
        };
        let commands = lift_selection(session, docs, up * if shift { 1.0 } else { 0.1 });
        if !commands.is_empty() {
            let mut edit = step(session, "Raise", commands);
            edit.merge = Some(format!(
                "lift {} {:?}",
                session.root, session.blocks.selection
            ));
            edits.push(edit);
        }
        return;
    }
    let cells = if lattice(session, content) {
        2.0
    } else if !shift {
        1.0
    } else {
        4.0
    };
    let (dx, dz) = if way.x.abs() >= way.y.abs() {
        (way.x.signum(), 0.0)
    } else {
        (0.0, way.y.signum())
    };
    let delta = (f64::from(dx) * cells, f64::from(dz) * cells);
    let fits = match content {
        Some(content) => move_fits(session, content, terrain, delta),
        None => Ok(()),
    };
    match fits {
        Ok(()) => {
            session.blocks.refused = None;
            let commands = move_all(session, content, docs, delta);
            if !commands.is_empty() {
                let mut edit = step(session, "Nudge", commands);
                edit.merge = Some(format!(
                    "nudge {} {:?}",
                    session.root, session.blocks.selection
                ));
                edits.push(edit);
            }
        }
        Err(why) => session.blocks.refused = Some((why, input.time)),
    }
}

/// Raises (or with a negative `by`, lowers) every selected piece of scenery by `by`
/// metres: its elevation over the ground, or its height when it stands at an absolute one.
fn lift_selection(session: &Session, docs: &crate::map::view::Docs, by: f64) -> Vec<Command> {
    let Some(objects) = docs.scenery["objects"].as_array() else {
        return Vec::new();
    };
    let document = session.path("scenery.json");
    objects
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            session
                .blocks
                .selection
                .iter()
                .any(|(kind, id)| *kind == Picked::Object && o["id"].as_str() == Some(id))
        })
        .map(|(i, o)| {
            let at = o["elevation"].as_f64().unwrap_or(0.0) + by;
            Command::Set {
                document: document.clone(),
                pointer: format!("/objects/{i}/elevation"),
                value: serde_json::json!((at * 1000.0).round() / 1000.0),
                at: None,
            }
        })
        .collect()
}

/// Turns everything Select holds by `by` degrees, each round its own origin (D142): a
/// unit, a camera or a piece of scenery by `by`, a building and a start by a quarter turn
/// its way, checked as the game checks them (one that would not stand stays, and the
/// view says why). Presses in a row fold into one undo step.
fn turn_selection(
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&crate::map::view::Docs>,
    by: f64,
    time: f64,
) -> Option<crate::tabs::Edit> {
    let (Some(content), Some(docs)) = (content, docs) else {
        return None;
    };
    let terrain = sim_terrain(session, content);
    let map = session.map.clone()?;
    let map_doc = session.path("map.json");
    let set = |document: &str, pointer: String, value: serde_json::Value| Command::Set {
        document: document.to_string(),
        pointer,
        value,
        at: None,
    };
    let quarter = if by < 0.0 { -90.0 } else { 90.0 };
    let mut commands = Vec::new();
    let mut refused = None;
    // A base turns its fruit round its hall spot by eighths (Shift: a quarter turn).
    let eighths = (if by.abs() >= 90.0 { 2 } else { 1 }) * if by < 0.0 { -1 } else { 1 };
    let mut turned_bases = Vec::new();
    for (kind, id) in session.blocks.selection.clone() {
        match kind {
            Picked::Base => {
                let Some(base) = bases::turned(&map, &id, eighths) else {
                    continue;
                };
                if let Some(t) = &terrain
                    && let Some(why) = bases::problem(&map, content, t, &base)
                {
                    refused = Some(why);
                    continue;
                }
                turned_bases.push(base);
            }
            Picked::Start => {
                let Some((i, start)) = map
                    .player_starts
                    .iter()
                    .enumerate()
                    .find(|(_, s)| s.player.to_string() == id)
                else {
                    continue;
                };
                let rotation = (f64::from(start.rotation.unwrap_or(0)) + quarter).rem_euclid(360.0);
                let mut turned = start_at(&map, content, start.player, start.x, start.z);
                turned.rotation = (rotation != 0.0).then_some(rotation as u32);
                if let Some(t) = &terrain
                    && let Err(why) = canopy_sim::mapcheck::start_problem(&map, content, t, &turned)
                {
                    refused = Some(why);
                    continue;
                }
                let current = &docs.map["playerStarts"][i];
                commands.extend(turn_start(&map_doc, i, current, turned.rotation));
            }
            Picked::Entity => {
                let Some((i, entity)) = map.entities.iter().enumerate().find(|(_, e)| e.id == id)
                else {
                    continue;
                };
                // Its place in map.json's entities, which edits address.
                let index = docs.map["entities"]
                    .as_array()
                    .and_then(|list| list.iter().position(|e| e["id"] == id.as_str()))
                    .unwrap_or(i);
                let definition = content.definition(entity.definition.as_str());
                let building =
                    definition.is_some_and(|d| d.kind == canopy_content::game::Kind::Building);
                if !building {
                    let rotation = (entity.rotation + by).rem_euclid(360.0);
                    commands.push(set(
                        &map_doc,
                        format!("/entities/{index}/rotation"),
                        serde_json::json!(rotation),
                    ));
                    continue;
                }
                // A building turns by quarter turns, kept on the building lattice.
                let rotation = (entity.rotation + quarter).rem_euclid(360.0);
                let (mut x, mut z) = (entity.position.x, entity.position.y);
                if let Some(f) = definition.and_then(|d| d.footprint.as_ref()) {
                    let turned = (rotation / 90.0).round() as i64 % 2 == 1;
                    let (w, d) = if turned {
                        (f.depth, f.width)
                    } else {
                        (f.width, f.depth)
                    };
                    (x, z) = on_lattice(x, z, w, d);
                }
                let why = terrain.as_deref().and_then(|t| {
                    problem(
                        &map,
                        content,
                        t,
                        &Placing::Definition(entity.definition.to_string()),
                        &Landing {
                            x,
                            z,
                            footprint: None,
                            rotation,
                        },
                        &[(Picked::Entity, entity.id.clone())],
                    )
                });
                if let Some(why) = why {
                    refused = Some(why);
                    continue;
                }
                commands.push(set(
                    &map_doc,
                    format!("/entities/{index}/rotation"),
                    serde_json::json!(rotation),
                ));
                if (x, z) != (entity.position.x, entity.position.y) {
                    commands.push(set(
                        &map_doc,
                        format!("/entities/{index}/position"),
                        serde_json::json!({"x": x, "y": z}),
                    ));
                }
            }
            Picked::Object => {
                if let Some((i, o)) = docs.scenery["objects"]
                    .as_array()
                    .and_then(|o| o.iter().enumerate().find(|(_, o)| o["id"] == id.as_str()))
                {
                    let yaw = o["yaw"].as_f64().unwrap_or(0.0);
                    let turned = (yaw + by.to_radians()).rem_euclid(std::f64::consts::TAU);
                    commands.push(set(
                        &session.path("scenery.json"),
                        format!("/objects/{i}/yaw"),
                        serde_json::json!(turned),
                    ));
                    commands.extend(patch::detach(&session.path("scenery.json"), i, o));
                }
            }
            Picked::Camera => {
                if let Some((i, c)) = docs.map["mission"]["cameras"].as_array().and_then(|list| {
                    list.iter()
                        .enumerate()
                        .find(|(_, c)| c["id"] == id.as_str())
                }) {
                    let yaw = c["yaw"].as_f64().unwrap_or(0.0) + by;
                    // Within a turn either way of north.
                    let yaw = (yaw + 180.0).rem_euclid(360.0) - 180.0;
                    commands.push(set(
                        &map_doc,
                        format!("/mission/cameras/{i}/yaw"),
                        serde_json::json!(yaw),
                    ));
                }
            }
        }
    }
    session.blocks.refused = refused.map(|why| (why, time));
    for base in &turned_bases {
        commands.extend(bases::put(session, docs, base, "Turn").commands);
    }
    if commands.is_empty() {
        return None;
    }
    let mut edit = step(session, "Turn", commands);
    edit.merge = Some(format!(
        "turn {} {:?}",
        session.root, session.blocks.selection
    ));
    Some(edit)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn op(tool: BlockTool, from: (i32, i32), to: (i32, i32)) -> BlockOp {
        BlockOp::new(tool, from, to)
    }

    /// A session on flat ground at level 1, 128 cells a side.
    fn flat_session() -> Session {
        let mut map: canopy_content::map::UtcMap = serde_json::from_value(serde_json::json!({
            "name": "Test",
            "size": 128,
            "playerStarts": [],
            "entities": [],
            "camps": [],
            "authoring": {"objects": [], "terrain": {
                "size": 128, "heights": "", "waterHeights": "", "waterFlow": "",
                "paint": []
            }}
        }))
        .expect("a test map");
        map.authoring.terrain = Blocks::flat(128).terrain(128);
        let mut session = Session::new("maps/test/flat.utcm");
        session.map = Some(map);
        session
    }

    fn documents(edit: &crate::tabs::Edit) -> Vec<String> {
        edit.commands
            .iter()
            .map(|c| match c {
                Command::Set { document, .. }
                | Command::Insert { document, .. }
                | Command::Remove { document, .. }
                | Command::Create { document, .. }
                | Command::Delete { document }
                | Command::Grid { document, .. }
                | Command::Patch { document, .. } => document.clone(),
                #[allow(unreachable_patterns)]
                _ => String::new(),
            })
            .collect()
    }

    /// The editor's own commit writes the curves and the rivers' flow with the grids, as
    /// MCP's does: a river drawn by the River tool lands in curves.json and
    /// water-flow.grid, a hill in curves.json and shape.grid, a lake's depth in
    /// curves.json, and a cell edit afterwards keeps all of them.
    #[test]
    fn the_curve_tools_commit_curves_and_flow() {
        use canopy_content::map::curves::{Hill, River};
        let mut session = flat_session();
        let (edit, id) = curve::create::<River>(
            &mut session,
            &[[20.0, 60.0], [60.0, 62.0], [62.0, 62.0], [100.0, 64.0]],
        )
        .expect("a river");
        let edit = edit.expect("a step");
        let written = documents(&edit);
        let has = |list: &[String], name: &str| list.iter().any(|d| d.ends_with(name));
        assert!(has(&written, "terrain/curves.json"), "{written:?}");
        assert!(has(&written, "terrain/water-flow.grid"), "{written:?}");
        assert_eq!(id, "river-1");
        let terrain = &session.map.as_ref().unwrap().authoring.terrain;
        assert_eq!(terrain.curves.rivers.len(), 1);
        // A point's surface dropping a level makes a waterfall.
        let edit = curve::edit::<River>(&mut session, &id, "River surface", |r, _| {
            r.surface = vec![2.25, 2.25, -0.75, -0.75]
        })
        .expect("a change")
        .expect("a step");
        assert!(has(&documents(&edit), "terrain/water-flow.grid"));
        let river = session
            .map
            .as_ref()
            .unwrap()
            .authoring
            .terrain
            .curves
            .rivers[0]
            .clone();
        assert_eq!(rivers::waterfalls(&river), 1);

        let (edit, _) = curve::create::<Hill>(
            &mut session,
            &[[30.0, 20.0], [50.0, 20.0], [50.0, 40.0], [30.0, 40.0]],
        )
        .expect("a hill");
        let written = documents(&edit.expect("a step"));
        assert!(has(&written, "terrain/curves.json"), "{written:?}");
        assert!(has(&written, "terrain/shape.grid"), "{written:?}");

        // A cell edit elsewhere keeps the curves as they are.
        let before = session
            .map
            .as_ref()
            .unwrap()
            .authoring
            .terrain
            .curves
            .clone();
        apply(&mut session, &op(BlockTool::Raise, (110, 110), (115, 115))).expect("a raise");
        let after = &session.map.as_ref().unwrap().authoring.terrain.curves;
        assert_eq!(&before, after);
    }

    /// A lake drawn by the Outline tool keeps its depth, and a ramp laid on a plateau's
    /// curve stands from the plateau down to the plain, each one step writing curves.json.
    #[test]
    fn a_lake_and_a_ramp_on_an_outline() {
        use canopy_content::map::outline::OutlineKind;
        let mut session = flat_session();
        let (edit, lake) = outlines::create(
            &mut session,
            &[[20.0, 20.0], [40.0, 20.0], [40.0, 34.0], [20.0, 34.0]],
            1,
            OutlineKind::Ground,
            &[],
        )
        .expect("an outline");
        assert!(edit.is_some());
        let edit = outlines::set_water(&mut session, &lake, 2.25, 0.4)
            .expect("a lake")
            .expect("a step");
        let terrain = &session.map.as_ref().unwrap().authoring.terrain;
        assert_eq!(terrain.curves.lakes.len(), 1);
        assert_eq!(terrain.outlines[0].kind, OutlineKind::Water);
        assert!(documents(&edit).iter().any(|d| d.ends_with("curves.json")));
        let (_, plateau) = outlines::create(
            &mut session,
            &[[70.0, 50.0], [100.0, 50.0], [100.0, 80.0], [70.0, 80.0]],
            2,
            OutlineKind::Ground,
            &[0, 1, 2, 3],
        )
        .expect("a plateau");
        // Halfway along its west side (from point 3 back to point 0), falling west.
        let edit = outlines::add_ramp(&mut session, &plateau, 3.5)
            .expect("a ramp")
            .expect("a step");
        assert!(documents(&edit).iter().any(|d| d.ends_with("curves.json")));
        let blocks = blocks_of(&session).unwrap();
        assert_eq!(blocks.curves.ramps.len(), 1);
        let r = &blocks.curves.ramps[0];
        assert_eq!(outlines::ramp_fits(&blocks, r, Some(0)), Ok((2, 1)));
        // Too short for its drop is refused with the reason.
        let refused =
            outlines::change_ramp(&mut session, &plateau, 0, "Ramp length", |r| r.length = 6);
        assert_eq!(refused.err().as_deref(), Some("Too short: needs 8 m"));
        outlines::remove_ramp(&mut session, &plateau, 0)
            .expect("removed")
            .expect("a step");
        assert!(blocks_of(&session).unwrap().curves.ramps.is_empty());
    }

    #[test]
    fn a_point_mirrored_edit_leaves_the_blocks_symmetric() {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        let raise = op(BlockTool::Raise, (40, 48), (59, 63));
        // A ramp down the plateau's east edge (blocks 56 to 63, rows 52 to 59).
        let mut ramp = op(BlockTool::Ramp, (0, 0), (0, 0));
        ramp.point = Some([44.0, 40.0]);
        ramp.ramp = ramp::Stamp {
            dir: 1,
            width: 8,
            length: 8,
        };
        for edit in [raise, ramp] {
            let start = blocks.at(edit.from.0, edit.from.1);
            let twin = Symmetry::Point.op(&edit, 256, side);
            change_mirrored(&mut blocks, &edit, start, Some(&twin), Symmetry::Point);
        }
        assert_eq!(blocks.at(61, 57).kind, BlockKind::Ramp, "the ramp is laid");
        for z in 0..side {
            for x in 0..side {
                let (a, b) = (blocks.at(x, z), blocks.at(side - 1 - x, side - 1 - z));
                assert_eq!((a.level, a.kind), (b.level, b.kind), "at {x}, {z}");
                // The twin ramp falls the other way, half a turn round.
                if a.kind == BlockKind::Ramp {
                    assert_eq!((a.ramp + 3) % 8 + 1, b.ramp);
                }
            }
        }
    }

    #[test]
    fn raising_across_the_mirror_line_lifts_every_column_once() {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        let middle = side / 2;
        let raise = op(BlockTool::Raise, (middle - 4, 10), (middle + 2, 12));
        let twin = Symmetry::MirrorX.op(&raise, 256, side);
        let start = blocks.at(raise.from.0, raise.from.1);
        let before = blocks.at(middle, 11).level;
        change_mirrored(&mut blocks, &raise, start, Some(&twin), Symmetry::MirrorX);
        for x in middle - 4..=middle + 3 {
            assert_eq!(blocks.at(x, 11).level, before + 1, "column {x}");
        }
    }

    #[test]
    fn round_cuts_the_turning_corners_of_a_plateau_only() {
        let mut blocks = Blocks::flat(256);
        for z in 20..26 {
            for x in 20..26 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let all = op(BlockTool::Round, (18, 18), (28, 28));
        let start = blocks.at(18, 18);
        change(&mut blocks, &all, start);
        assert_eq!(blocks.at(20, 20).cut, Cut::NorthWest);
        assert_eq!(blocks.at(25, 20).cut, Cut::NorthEast);
        assert_eq!(blocks.at(25, 25).cut, Cut::SouthEast);
        assert_eq!(blocks.at(20, 25).cut, Cut::SouthWest);
        // Along the straight edges and inside, nothing is cut.
        assert_eq!(blocks.at(22, 20).cut, Cut::None);
        assert_eq!(blocks.at(22, 22).cut, Cut::None);
    }
}
