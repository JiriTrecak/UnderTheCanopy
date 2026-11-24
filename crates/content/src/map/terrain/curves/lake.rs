//! Lakes: the free water of an outline of kind `water`, its surface and depth its own.

use crate::map::blocks::{
    BASE_HEIGHT, Block, BlockKind, LEVEL_HEIGHT, MAX_LEVEL, SHALLOW_DEPTH, WATER_BELOW,
};
use crate::map::outline::{Outline, OutlineKind};
use serde::{Deserialize, Serialize};

/// The free water of an outline of kind `water`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lake {
    /// The outline's id.
    pub outline: String,
    /// The water's surface, metres.
    pub surface: f32,
    /// How deep its bed lies under the surface, metres.
    pub depth: f32,
}

/// The deepest water a lake or river may have, metres.
pub const MAX_DEPTH: f32 = 12.0;

/// The level whose water (a quarter level under it, D141) lies nearest `surface`.
pub fn level_for(surface: f32) -> u8 {
    ((surface + WATER_BELOW - BASE_HEIGHT) / LEVEL_HEIGHT)
        .round()
        .clamp(0.0, f32::from(MAX_LEVEL)) as u8
}

/// Shallow water to `depth` (wading depth at most), else deep.
pub fn water_kind(depth: f32) -> BlockKind {
    if depth <= SHALLOW_DEPTH + 1e-4 {
        BlockKind::Shallow
    } else {
        BlockKind::Deep
    }
}

impl Lake {
    pub fn kind(&self) -> BlockKind {
        water_kind(self.depth)
    }

    pub fn level(&self) -> u8 {
        level_for(self.surface)
    }

    pub fn bed(&self) -> f32 {
        self.surface - self.depth
    }
}

/// The block a cell inside `o` takes over `under`: its kind's, a lake's water at the level
/// nearest its surface.
pub fn outline_block(o: &Outline, lakes: &[Lake], under: Block) -> Block {
    let mut block = o.block(under);
    if o.kind == OutlineKind::Water
        && let Some(lake) = lakes.iter().find(|l| l.outline == o.id)
    {
        block.level = lake.level();
        block.kind = lake.kind();
    }
    block
}
