//! The terrain maker: what a map is authored as (blocks, ramps, slopes, the sculpted shape,
//! outlines, lakes, rivers and hills, the painted ground) and how it is made into the
//! grids the map stores (heights, water, flow, closed cells). The editor and the scene
//! use it; the simulation reads only what it makes, never the blocks or curves.
//!
//! Deterministic: plain `f64` arithmetic and `sqrt` only, in index order.

pub mod blocks;
pub mod curves;
pub mod outline;
pub mod paint;
pub mod ramp;
pub mod shape;
pub mod slope;

use super::{DRY_WATER_HEIGHT, HEIGHT_MAX, MAP_HALO, TerrainData, grid};
