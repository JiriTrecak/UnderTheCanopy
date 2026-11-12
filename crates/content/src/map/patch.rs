//! Patches (D169): a map's procedural dressing as one object. A patch is an outline (a
//! blob, one or more rings), a recipe (`landscape/patches/<name>.json`, [`crate::patch`]),
//! a seed and a density; the editor makes ordinary scenery and ground details from it,
//! each tagged with the patch's id, so the game needs nothing of its own for it.
//!
//! Patches live in the map package's `patches.json` (`{"patches": […]}`, absent without
//! any). They are the editor's: the simulation and the renderer never read them, only
//! the scenery, details and ground paint they made. A patch whose recipe paints a soil
//! owns those ground cells (`painted`, with what they held before), so its paint goes
//! with it too.

use serde::{Deserialize, Serialize};

/// Most patches a map may hold.
pub const MAX_PATCHES: usize = 4096;
/// Most points a patch's outline may have, over all its rings.
pub const MAX_OUTLINE_POINTS: usize = 4096;
/// The density range of a patch, against its recipe's own (1).
pub const DENSITY: std::ops::RangeInclusive<f64> = 0.1..=3.0;

fn one() -> f64 {
    1.0
}

fn is_one(v: &f64) -> bool {
    *v == 1.0
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

/// One patch of a map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Patch {
    /// Unique among the map's patches; the scenery and details it made carry it as their
    /// `patch`.
    pub id: String,
    /// The recipe it is made from (`patch.<name>`).
    pub recipe: String,
    /// What its chances come from: the same outline, recipe, density and seed make the
    /// same pieces.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub seed: u64,
    /// How dense it is against its recipe (1), 0.1–3.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub density: f64,
    /// Its outline: rings of world points (x, z), filled even-odd, so a ring inside
    /// another is a hole.
    pub outline: Vec<Vec<[f64; 2]>>,
    /// The ground cells it painted with its recipe's soil and what each held before, so
    /// the paint goes with it: runs of `[z, x, length, value]` in world cells. The editor
    /// writes it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub painted: Vec<[i32; 4]>,
}
