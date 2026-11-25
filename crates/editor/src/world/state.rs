//! The block editor's state in a map's session: the tool and its settings, the view,
//! the selection and what the view keeps between frames.

use super::*;
use crate::map::tools::Picked;
use canopy_content::map::blocks::{BlockKind, Blocks};
use egui::Rect;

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
    pub(super) const ALL: [Symmetry; 4] = [
        Symmetry::None,
        Symmetry::Point,
        Symmetry::MirrorX,
        Symmetry::MirrorZ,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Symmetry::None => "Off",
            Symmetry::Point => "Point",
            Symmetry::MirrorX => "Left–right",
            Symmetry::MirrorZ => "Top–bottom",
        }
    }

    /// The symmetry MCP and captures name: `off` (or `none`), `point`, `x` or `z`.
    pub fn named(name: &str) -> Result<Self, String> {
        match name {
            "off" | "none" => Ok(Symmetry::None),
            "point" => Ok(Symmetry::Point),
            "x" => Ok(Symmetry::MirrorX),
            "z" => Ok(Symmetry::MirrorZ),
            other => Err(format!("No symmetry {other}: off, point, x or z")),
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
    pub(super) fn column(self, c: (i32, i32), side: i32) -> (i32, i32) {
        match self {
            Symmetry::None => c,
            Symmetry::Point => (side - 1 - c.0, side - 1 - c.1),
            Symmetry::MirrorX => (side - 1 - c.0, c.1),
            Symmetry::MirrorZ => (c.0, side - 1 - c.1),
        }
    }

    /// `op` done in the mirror.
    pub(super) fn op(self, op: &BlockOp, size: u32, side: i32) -> BlockOp {
        let mut action = op.action.clone();
        if let Action::Ramp { point, .. } | Action::Cut { point, .. } = &mut action {
            *point = point.map(|p| self.point(p, size));
        }
        BlockOp {
            area: Area {
                from: self.column(op.area.from, side),
                to: self.column(op.area.to, side),
                path: op.area.path.iter().map(|p| self.point(*p, size)).collect(),
                ..op.area.clone()
            },
            action,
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
    pub(super) fn id() -> egui::Id {
        egui::Id::new("map-panels")
    }

    pub fn get(ctx: &egui::Context) -> Self {
        ctx.data_mut(|d| d.get_temp(Self::id()).unwrap_or_default())
    }

    pub fn set(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }
}

/// Ground's brush (D188): its radius in metres, how much a stroke paints (0–1), the outer
/// share of the radius over which it fades, and how much of it its flecks take away (0–1,
/// the Speckle preset).
#[derive(Debug, Clone, PartialEq)]
pub struct GroundBrush {
    pub radius: f32,
    pub strength: f32,
    pub falloff: f32,
    pub noise: f32,
}

impl Default for GroundBrush {
    fn default() -> Self {
        Self {
            radius: 3.0,
            strength: 0.5,
            falloff: 0.6,
            noise: 0.0,
        }
    }
}

impl GroundBrush {
    /// The stroke's weights as the painting takes them.
    pub fn sculpt(&self) -> sculpt::Sculpt {
        sculpt::Sculpt {
            strength: self.strength,
            falloff: self.falloff,
            noise: self.noise,
            ..sculpt::Sculpt::default()
        }
    }
}

/// Where Ramp's ramp goes for a pointer cell, stamp and map generation.
#[derive(Debug, Clone)]
pub struct RampHover {
    pub(super) key: ((i32, i32), canopy_content::map::ramp::Stamp, Option<u64>),
    pub(super) found: Option<canopy_content::map::ramp::Located>,
}

/// The block editor's state in a map's session: what the view shows and the tool, then
/// in groups the tools' settings, the selection, the caches, the pickers' choices read
/// from the content, and one-frame requests.
#[derive(Debug, Clone)]
pub struct State {
    pub tool: BlockTool,
    /// The map editor's mode (Layout, Terrain, Detail), kept with the map's session.
    pub mode: toolbar::Mode,
    /// The toolbar's category (D142), and what its categories and subtools last held.
    pub category: toolbar::Category,
    pub memory: toolbar::Memory,
    /// The Layout mode's view and readouts.
    pub layout: layout::Layout,
    /// What the view shows: the mode's own (Terrain the blocks, Detail the generated
    /// world, Layout its sheet), split with the generated world while Keep detail is on,
    /// or where ground units can walk (H) or a mission's tech (U) over it.
    pub view: View,
    /// Keep detail (V): Layout and Terrain show the generated world beside their own.
    pub keep_detail: bool,
    /// In the split view, whether the pointer works in the right pane (the generated
    /// world); kept through a drag.
    pub right_pane: bool,
    pub symmetry: Symmetry,
    /// Block tools follow a brush stroke instead of a box (B).
    pub brush: bool,
    /// Block tools and Cells fill the loop a drag draws (B again).
    pub lasso: bool,
    pub drag: Option<Drag>,
    /// The view looks through this saved camera; the editor's own camera to return to.
    pub looking: Option<(String, crate::map::Camera)>,
    /// A reference picture over the view, and the view presets (I).
    pub reference: reference::Reference,
    /// The light layer (M7): shown, what it has selected, its budget overlay.
    pub lights: lights::State,
    /// The map panel's state.
    pub settings: settings::State,
    /// The mission script's view is open (the Map panel's Lua), and its API search.
    pub script_open: bool,
    pub script_search: String,
    pub tools: Tools,
    pub selection: Selection,
    pub caches: Caches,
    pub pickers: Pickers,
    pub requests: Requests,
}

/// What each tool lays and how.
#[derive(Debug, Clone)]
pub struct Tools {
    /// The kind Paint and Cells lay down.
    pub kind: BlockKind,
    pub cell_kind: BlockKind,
    /// The soil Ground paints, the wall Walls paints, the grass Grass paints (values of
    /// [`Pickers`]' lists).
    pub ground: u8,
    pub wall: u8,
    pub grass: u8,
    /// The block tools' brush radius in metres (0: the blocks the stroke crosses), and
    /// Cells', Walls' and Grass' in cells ([`super::BLOCKS`], [`super::CELLS`]).
    pub blocks_radius: f32,
    pub cells_radius: f32,
    /// Shape's brush and its radius in metres.
    pub sculpt: sculpt::Sculpt,
    pub shape_radius: f32,
    /// Shape draws the ground's contours and where a house cannot stand.
    pub contours: bool,
    /// Ground's brush (D188).
    pub ground_brush: GroundBrush,
    /// What Slope's last click would say (the level it levels a hill at).
    pub slope: slope::SlopeMode,
    pub slope_note: Option<String>,
    /// What Ramp lays (D160), and why it does not fit where the pointer is.
    pub ramp: canopy_content::map::ramp::Stamp,
    pub ramp_note: Option<String>,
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
    /// What Place puts down.
    pub placing: Placing,
    /// Who placed units and buildings belong to: 0 no one, else that player.
    pub owner: u8,
    /// Place and move scenery and cameras freely instead of metre by metre (X); units and
    /// camps keep cell centres, buildings, starts and nodes the building lattice.
    pub free: bool,
    /// Where Place's picker stands: category, group, search.
    pub place_category: usize,
    pub place_group: usize,
    pub place_search: String,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            kind: BlockKind::default(),
            cell_kind: BlockKind::Ice,
            ground: 1,
            wall: 0,
            grass: 1,
            blocks_radius: 6.0,
            cells_radius: 2.0,
            sculpt: sculpt::Sculpt::default(),
            shape_radius: 12.0,
            contours: true,
            ground_brush: GroundBrush::default(),
            slope: slope::SlopeMode::default(),
            slope_note: None,
            ramp: canopy_content::map::ramp::Stamp::default(),
            ramp_note: None,
            detail: detail::Brush::default(),
            scatter: scatter::Brush::default(),
            patch: patch::Tool::default(),
            outline: outlines::Tool::default(),
            river: rivers::Tool::default(),
            hill: hills::Tool::default(),
            placing: Placing::default(),
            owner: 1,
            free: false,
            place_category: 0,
            place_group: 0,
            place_search: String::new(),
        }
    }
}

/// What Select holds and points at.
#[derive(Debug, Clone, Default)]
pub struct Selection {
    pub items: Vec<(Picked, String)>,
    /// Where Select's last click landed: a click again there takes the next of what lies
    /// under it (`picking::cycled`).
    pub last_click: Option<egui::Pos2>,
    /// What a click of Select would pick where the pointer is (its hover), and how many
    /// things lie there.
    pub hovered: Option<(Picked, String)>,
    pub hovered_count: usize,
    /// What the right click's menu is open on (Lock, D175).
    pub context: Option<(Picked, String)>,
    /// The ramp Select (or Ramp) holds, an index into the map's ramps, and why the
    /// panel's last change to it was refused.
    pub ramp: Option<usize>,
    pub ramp_refused: Option<String>,
    /// Why the last arrow-key nudge was refused, and when (`egui` time): the view says so
    /// for a moment.
    pub refused: Option<(String, f64)>,
}

/// What the view keeps between frames so as not to work it out again.
#[derive(Debug, Clone, Default)]
pub struct Caches {
    /// The map's blocks as last decoded, and the load they came from (for what the view
    /// draws and hovers; edits decode them afresh).
    pub(super) decoded: Option<(Option<u64>, std::sync::Arc<Blocks>)>,
    /// The minimap's picture, drawn again when the map changes.
    pub minimap: Option<minimap::Cache>,
    /// The block view's mesh in strips, kept between builds of the scene.
    pub mesh: mesh::MeshCache,
    /// While a drag is under way, the map shows what it will do: the terrain as it was
    /// before the drag, to go back to, what the preview last showed and the blocks it
    /// applied (the next preview applies only what differs from them).
    pub preview: Option<Preview>,
    /// The drag that just ended: the terrain its preview showed and the blocks it applied,
    /// for its step to apply only what differs (taken by the step, or dropped that frame).
    pub(super) shown: Option<(Box<canopy_content::map::TerrainData>, Blocks)>,
    /// The pictures of the strip's pickers, for the map's biome.
    pub palette: palette::Palette,
    /// What the hovered brush would lay, as last worked out (`brush_preview`).
    pub ghosts: brush_preview::Cache,
    /// Where Ramp's ramp goes for the pointer: worked out again only when the pointer's
    /// cell, the stamp or the map change.
    pub ramp_hover: Option<RampHover>,
    /// The view's last projection and rectangle (captures find world points on screen).
    pub last_view: Option<(glam::Mat4, Rect)>,
}

/// What the pickers offer, read from the content and the map's biome.
#[derive(Debug, Clone, Default)]
pub struct Pickers {
    /// The soils the map's biome offers: (value, name, texture).
    pub grounds: Vec<(u8, String, String)>,
    /// The walls and grass kinds the map's biome offers: (value, name).
    pub walls: Vec<(u8, String)>,
    pub grasses: Vec<(u8, String)>,
    /// What Place can put down.
    pub catalog: catalog::Catalog,
    /// The biomes the map panel's picker offers.
    pub biomes: Vec<settings::BiomeInfo>,
    /// The atmospheres the map panel's picker offers, and the content they were read from.
    pub atmospheres: Vec<crate::atmosphere::AtmosphereInfo>,
    pub atmospheres_source: usize,
    /// The water profiles the map panel's picker offers: id and name.
    pub waters: Vec<(String, String)>,
    /// The weathers the map panel's picker offers: id and name.
    pub weathers: Vec<(String, String)>,
}

/// What is asked of the next frames, taken once done.
#[derive(Debug, Clone, Default)]
pub struct Requests {
    /// A mode change showed another view: the scene is placed again.
    pub restage: bool,
    /// Open the Ground textures window (D172).
    pub open_ground: bool,
    /// Write the map picker's picture (the panel's button).
    pub write_picture: bool,
    /// Open the chosen tool's picker (captures).
    pub open_picker: bool,
    /// The press under way began while a picker was open: it only closes the picker.
    pub dismissing: bool,
    /// A placement's twin in the mirror, made once the map has taken the first.
    pub twin: Option<Twin>,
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
            category: toolbar::Category::default(),
            memory: toolbar::Memory::default(),
            layout: layout::Layout::default(),
            view: View::Blocks,
            keep_detail: false,
            right_pane: false,
            symmetry: Symmetry::default(),
            brush: false,
            lasso: false,
            drag: None,
            looking: None,
            reference: reference::Reference::default(),
            lights: lights::State::default(),
            settings: settings::State::default(),
            script_open: false,
            script_search: String::new(),
            tools: Tools::default(),
            selection: Selection::default(),
            caches: Caches::default(),
            pickers: Pickers::default(),
            requests: Requests::default(),
        };
        presets::remembered(&mut state);
        state
    }
}
