//! The block editor (D80): a map is shaped as blocks, one per cell (D190), and its
//! heights, water and closed cells are made from them: raise and lower, set a level, paint
//! a kind, ramps laid on a cliff's edge as objects (`ramps`, D160), diagonal cuts, and the
//! face each cliff takes. Block tools work on a dragged box or along a brush stroke; the
//! Detail mode shows the world the biome makes of the blocks.
//!
//! Every edit changes the blocks, makes the map's grids from them (`Blocks::apply`) and
//! becomes one undo step: the blocks and closed cells whole, heights and water as patches
//! over what changed.
//!
//! Where things are: the tools' table ([`TOOLS`], `tool.rs`), the editor's state
//! (`state.rs`), the edits without egui (`edit.rs`, `resize.rs`), Select's and Place's
//! work (`select.rs`, `placement.rs`), the view driving the tools' hooks (`view.rs`,
//! `frame.rs`), and a module per tool.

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
pub mod resize;
pub mod rivers;
pub mod scatter;
pub mod script;
pub mod sculpt;
pub mod settings;
pub mod slope;
mod strip;
pub mod toolbar;

mod blocks_tool;
mod edit;
mod frame;
mod geom;
mod placement;
mod select;
mod state;
mod tool;
mod view;

pub use edit::*;
pub use placement::*;
use select::*;
pub use state::*;
pub use tool::*;
pub use view::*;

use crate::map::Session;
use crate::map::tools::Picked;
