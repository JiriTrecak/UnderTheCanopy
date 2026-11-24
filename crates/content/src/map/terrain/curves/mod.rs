//! The curves laid over the outlines (D191, phases 2 and 3, and hills), kept in
//! `terrain/curves.json` (`{"lakes": […], "ramps": […], "rivers": […], "hills": […]}`, each
//! list left out while empty, the file absent without any):
//!
//! - **Lakes**: an outline of kind `water` takes a free `surface` (metres) and a `depth`
//!   from its lake ([`Lake`], keyed by the outline's id). Its cells become water, shallow
//!   when the depth is at most wading depth, else deep, at the level whose water lies
//!   nearest the surface (so the generator reads them as any water); the water's surface
//!   and bed are the lake's own, not the level's (D141's quarter level). Its edges are
//!   sheer. A water outline without a lake is deep water at its own level.
//! - **Ramps on outlines** ([`EdgeRamp`]): today's ramps (D160) on an outline's edge at any
//!   angle, falling straight out from the curve (or into it) where they stand, sized in
//!   metres. Each keeps its outline's id and its place along the curve, so moving the
//!   outline's points moves it; their ground is made as every placed ramp's is
//!   ([`super::blocks::Blocks::ramp_ground`]).
//! - **Rivers** ([`River`]): open curves whose control points each carry a surface height,
//!   a width and a depth, interpolated along the curve. Cells whose middle lies within the
//!   river's width take water, their level from the surface; the water's surface and bed
//!   come from the curve vertex by vertex, so the surface slopes along the river. Where its
//!   surface falls more than [`FALL_DROP`] within [`FALL_RUN`] along the course the river
//!   is a **waterfall** there (the stretches steeper than one in two): its cells are deep,
//!   white, and foam spreads over [`FOAM_REACH`] below it. Where it is no deeper than
//!   wading depth it is a **ford**: shallow water whose surface lies [`FORD_BELOW`] under
//!   its level's ground, so its banks meet the water without a step and units wade across.
//!   The flow runs along the curve downhill into `water-flow.grid` (x, z, foam).
//! - **Hills** ([`Hill`]): closed curves raising (or sinking) the sculpted shape (D122)
//!   inside them by `height`, eased in over `falloff` metres from the curve. They add to
//!   the shape the brushes made, easing out to nothing near locked corners (water, ice,
//!   ramps, voids), so removing one gives the shape back as it was.
//!
//! Everything here is made into the cells and grids the map stores (blocks, heights,
//! water, flow, shape): the simulation never reads the curves. Plain `f64` arithmetic and
//! `sqrt` only, in index order.

mod check;
mod edge_ramp;
mod hill;
mod lake;
mod river;
#[cfg(test)]
mod tests;

pub use check::{check, ramp_problems};
pub use edge_ramp::{Direction, EdgeRamp, edge_fit, follow};
pub use hill::{HILL_RANGE, Hill, LOCK_FADE};
pub use lake::{Lake, MAX_DEPTH, level_for, outline_block, water_kind};
pub use river::{
    Carved, FALL_DROP, FALL_RUN, FOAM_REACH, FORD_BELOW, FORD_EASE, RIVER_WIDTH, Reach, River,
    Steep, Wet, carve, flow_grid,
};

use crate::map::blocks::{Block, BlockKind, Blocks, Cut};
use crate::map::outline::{self, Outline, OutlineKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The curves of a map besides its outlines.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Curves {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lakes: Vec<Lake>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ramps: Vec<EdgeRamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rivers: Vec<River>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hills: Vec<Hill>,
}

impl Eq for Curves {}

impl Curves {
    pub fn is_empty(&self) -> bool {
        self.lakes.is_empty()
            && self.ramps.is_empty()
            && self.rivers.is_empty()
            && self.hills.is_empty()
    }

    /// The lake of outline `id`.
    pub fn lake(&self, id: &str) -> Option<&Lake> {
        self.lakes.iter().find(|l| l.outline == id)
    }

    /// Lakes and ramps whose outline is gone (or, for a lake, no longer water) go too.
    pub fn prune(&mut self, outlines: &[Outline]) {
        let water = |id: &str| {
            outlines
                .iter()
                .any(|o| o.id == id && o.kind == OutlineKind::Water)
        };
        self.lakes.retain(|l| water(&l.outline));
        self.ramps
            .retain(|r| outlines.iter().any(|o| o.id == r.outline));
    }
}

/// The blocks the outlines (with their lakes) and the rivers make over the base layer
/// `base` (`side` × `side` cells).
pub fn lay(outlines: &[Outline], curves: &Curves, base: &[Block], side: u32) -> Vec<Block> {
    let (mut columns, _) = outline::rasterise(outlines, &curves.lakes, base, side);
    if !curves.rivers.is_empty() {
        let carved = carve(&curves.rivers, side);
        for (&i, wet) in &carved.cells {
            let Some(cell) = columns.get_mut(i as usize) else {
                continue;
            };
            *cell = Block {
                level: level_for(wet.surface),
                kind: if wet.falls {
                    BlockKind::Deep
                } else {
                    water_kind(wet.depth)
                },
                cut: Cut::None,
                ramp: 0,
                style: cell.style,
            };
        }
    }
    columns
}

/// The water the curves give the cells, beside their levels' (D141): which cells hold a
/// lake's or a river's own water, and its surface and bed at their vertices.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FreeWater {
    /// Per cell (sparse), the lake (its index in `lakes`) whose water it holds.
    pub lake_cells: BTreeMap<u32, usize>,
    /// The lakes' surfaces and beds.
    pub lakes: Vec<(f32, f32)>,
    pub rivers: Carved,
}

impl FreeWater {
    /// The free surface and bed at vertex `v` of water held by cell `c` (indices, halo
    /// included), if that cell holds a lake's or a river's.
    pub fn at(&self, c: u32, v: u32) -> Option<(f32, f32)> {
        if self.rivers.cells.contains_key(&c) {
            let w = self.rivers.vertices.get(&v)?;
            return Some((w.surface, w.bed));
        }
        self.lake_cells.get(&c).map(|&k| self.lakes[k])
    }
}

impl Blocks {
    /// The lakes' and rivers' own water over these blocks, when the map has any.
    pub fn free_water(&self) -> Option<FreeWater> {
        let lakes: Vec<(usize, &Lake)> = self
            .outlines
            .iter()
            .enumerate()
            .filter(|(_, o)| o.kind == OutlineKind::Water)
            .filter_map(|(i, o)| self.curves.lake(&o.id).map(|l| (i, l)))
            .collect();
        if lakes.is_empty() && self.curves.rivers.is_empty() {
            return None;
        }
        let _span = tracing::info_span!("blocks_free_water").entered();
        let mut out = FreeWater::default();
        if !lakes.is_empty() {
            // A water cell is a lake's when the topmost water outline over its middle is.
            let water: Vec<Outline> = self
                .outlines
                .iter()
                .filter(|o| o.kind == OutlineKind::Water)
                .cloned()
                .collect();
            let lake_of: Vec<Option<usize>> = water
                .iter()
                .map(|o| self.curves.lakes.iter().position(|l| l.outline == o.id))
                .collect();
            out.lakes = self
                .curves
                .lakes
                .iter()
                .map(|l| (l.surface, l.bed()))
                .collect();
            for (cell, label) in outline::middles(&water, self.side) {
                let Some(k) = lake_of[usize::from(label) - 1] else {
                    continue;
                };
                if self
                    .columns
                    .get(cell as usize)
                    .is_some_and(|b| b.kind.water())
                {
                    out.lake_cells.insert(cell, k);
                }
            }
        }
        if !self.curves.rivers.is_empty() {
            out.rivers = carve(&self.curves.rivers, self.side);
        }
        Some(out)
    }
}
