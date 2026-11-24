//! The world made from a map's blocks (D80, D125). Every map is built the same way: the
//! blocks give the levels, every drop between levels is a sheer wall from its top to its
//! foot in the biome's wall texture, the ground is the map's own paint, cell by cell, and
//! everything standing on it is placed by hand. Nothing is scattered, strewn or painted
//! by rule. The simulation never sees any of it; it reads the heights, water and closed
//! cells the blocks made (`Blocks::apply`).
//!
//! - **Ground**: the painted layers' weights (`terrain/paint.grid`, D188), for the map preview
//!   and the grass.
//! - **Walls**: a mesh along every steep drop, from contours of the heights between
//!   levels: a flat cap over the drop's steep cell, then straight down past its foot.
//! - **Water**: shallow and deep water side by side at one level, the surface under the
//!   banks.
//! - **Voids** fall into the biome's abyss.

use canopy_content::map::blocks::{BlockKind, Blocks, LEVEL_HEIGHT};
use canopy_content::map::{PaintLayer, TerrainData, UtcMap, grid::Grid, paint};
use canopy_render::dressing::{CliffMesh, DressingDesc};
use canopy_render::environment::{BiomeConfig, BlockLook};
use canopy_render::terrain::WallCaps;
use canopy_render::terrain::rocks::RockLayout;

mod cells;
mod kit;
mod sink;
mod tops;
mod walls;
mod water;

use cells::Heights;
pub(crate) use cells::{Cells, classify};
use sink::{abyss, behind_walls, ease_bare_ground, soften_ramp_sides};
use tops::ground_tops;
use walls::cliffs;
use water::{level_water, soft_banks};

// What counts as a cliff (D159): one set of rules every pass reads ([`steep`]). A drop
// across a cell edge of `WALL_STEP` makes a wall (`RAMP_STEP` beside a ramp, `SLOPE_STEP`
// on a hill); a wall stands as kit rock, or as the plain wall where no kit stands
// ([`cliffs`]); behind it, and only there, the ground drops as one sheer sheet, never
// higher than the wall's top before it ([`behind_walls`]); nothing else softens or moves
// the ground there, and elsewhere the ground is never steeper
// than `STEEPEST_GROUND` ([`ease_bare_ground`]). So no sheer ground shows with no rock
// before it, the terrain's shader taking every sheer triangle for that sheet.

/// The least drop across a cell edge that makes a wall: half a level, deeper than a
/// shallow water's bed lies under its bank (D141). Nothing beside one is softened.
const WALL_STEP: f32 = LEVEL_HEIGHT * 0.5;

/// The least drop beside a ramp that makes a wall: steeper than a ramp ever falls (a
/// level over eight cells at the most). Lower drops beside it slope instead.
const RAMP_STEP: f32 = LEVEL_HEIGHT * 0.14;

/// The least drop across a cell edge on a hill (D128) that makes a wall: steeper than its
/// flanks ever rise (`canopy_content::map::slope::FLANK`, a little more on a narrow hill), so
/// only the cliff a hill leans on stands on its cells, down to where the hill meets it.
const SLOPE_STEP: f32 = LEVEL_HEIGHT * 0.4;

/// The most the drawn ground rises across a cell edge where no wall stands, metres: no
/// triangle of it is then steeper than 60°, where the terrain's shader takes ground for
/// the sheer sheet behind a kit's rock (`BACKING_SLOPE` in `terrain.wgsl`). Ground a hill
/// and a sculpted shape steepen together past it is eased ([`ease_bare_ground`]).
const STEEPEST_GROUND: f32 = 1.2;

/// How low a drop a tail follows before it ends.
const TAIL_END: f32 = 0.25;

/// The most a tail's top falls in one of its metre steps. Ground falling faster beside a
/// wall's end is a hill's flank, not a cliff dying into it: the wall ends there, its last
/// piece against the flank, rather than a piece sheared down it.
const TAIL_FALL: f32 = 1.0;

/// Whether a drop is a wall's for the least drop `step` that makes one: the one test of
/// it, with a millimetre's slack so a drop of just that (a hill's 1.2 m against its cliff,
/// as the levels' floats store it) is one everywhere.
fn steep(drop: f32, step: f32) -> bool {
    drop >= step - 1e-3
}

// The rules agree with each other and with the hills' (D158): a hill's flank is never a
// wall (nor sheer: 85 cm a cell is 40°), a ramp's side is a wall where a hill's would not
// be, and a tail runs on only where no wall stands and stops before ground steep enough
// for one.
const _: () = {
    use canopy_content::map::slope::STEEPEST_FLANK;
    assert!(STEEPEST_FLANK < STEEPEST_GROUND);
    assert!(STEEPEST_GROUND <= SLOPE_STEP);
    assert!(STEEPEST_FLANK < SLOPE_STEP);
    assert!(SLOPE_STEP <= WALL_STEP);
    assert!(RAMP_STEP < SLOPE_STEP);
    assert!(TAIL_END < RAMP_STEP);
    assert!(TAIL_FALL < SLOPE_STEP);
    // A placed ramp (D160) falls gentler than a wall along its middle.
    use canopy_content::map::ramp::CELLS_PER_LEVEL;
    assert!(LEVEL_HEIGHT / (CELLS_PER_LEVEL as f32) < RAMP_STEP);
};

/// What the generator made: the map with its ground and the walls the renderer draws.
pub struct Generated {
    pub map: UtcMap,
    pub dressing: DressingDesc,
    /// The walls' tops, drawn as the ground ([`canopy_render::terrain::TerrainDesc::caps`]).
    pub caps: WallCaps,
    /// The cliff kits' pieces along the walls ([`canopy_render::terrain::TerrainDesc::rocks`]).
    pub rocks: Option<RockLayout>,
    /// The sculpted ground's offset per vertex (D122, centimetres) the ground was raised
    /// by, when the map has a shape: what units and scenery stand on too.
    pub surface: Option<Vec<i16>>,
    /// The ground per vertex before the walls sink behind them: what grass stands on.
    pub standing: Vec<f32>,
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The world made from `map`'s blocks for `biome`, when the map has blocks and the biome
/// a `blocks` look.
pub fn generate(map: &UtcMap, biome: &BiomeConfig) -> Option<Generated> {
    let recipe = biome.blocks.as_ref()?;
    let terrain = &map.authoring.terrain;
    let blocks = Blocks::of(terrain)?.ok()?;
    let _span = tracing::info_span!("blocks_generate").entered();
    let span = terrain.span() as usize;
    let cells = classify(&blocks, span);
    let mut out = map.clone();
    ground(&mut out.authoring.terrain, &cells);
    let banks = soft_banks(
        &out.authoring.terrain,
        &cells,
        blocks.surface_offsets().as_deref(),
    );
    let shaped = shape(
        &mut out.authoring.terrain,
        &blocks,
        &cells,
        recipe,
        banks.as_deref(),
    );
    let terrain = &mut out.authoring.terrain;
    terrain.paint = painted_layers(terrain, biome);
    Some(Generated {
        map: out,
        dressing: DressingDesc {
            cliffs: shaped.cliffs,
        },
        caps: shaped.caps,
        rocks: shaped.rocks,
        surface: shaped.surface,
        standing: shaped.standing,
    })
}

/// What [`shape`] made of the ground.
struct Shaped {
    cliffs: Vec<CliffMesh>,
    caps: WallCaps,
    rocks: Option<RockLayout>,
    surface: Option<Vec<i16>>,
    standing: Vec<f32>,
    /// Per terrain cell, how high the top of the rock before its ground stands (−∞: none,
    /// [`cliffs`]).
    #[cfg_attr(not(test), expect(dead_code))]
    rock: Vec<f32>,
}

/// The ground's shape and the walls on it, in one pass from one decision (D159): the
/// abyss, the sculpted surface, the walls and where their rock stands ([`cliffs`]), the
/// drop behind that rock, under its top ([`behind_walls`]), and the ground no wall stands
/// on never sheer ([`ease_bare_ground`]).
fn shape(
    terrain: &mut canopy_content::map::TerrainData,
    blocks: &Blocks,
    cells: &Cells,
    recipe: &BlockLook,
    banks: Option<&[f32]>,
) -> Shaped {
    abyss(terrain, blocks, recipe);
    // The sculpted ground (D122) and the soft banks ([`soft_banks`]) over all of it: walls
    // are still found where the levels drop (`base`), and everything stands on the surface.
    let base = terrain.heights.0.clone();
    let mut surface = blocks.surface_offsets();
    if let Some(banks) = banks {
        let offsets = surface.get_or_insert_with(|| vec![0; banks.len()]);
        for (cm, &m) in offsets.iter_mut().zip(banks) {
            *cm = cm.saturating_add((m * 100.0).round() as i16);
        }
    }
    if let Some(offsets) = &surface {
        let bytes = &mut terrain.heights.0;
        for (i, &cm) in offsets.iter().enumerate() {
            if cm != 0 {
                let at = i * 4;
                let h =
                    f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
                        + f32::from(cm) / 100.0;
                bytes[at..at + 4].copy_from_slice(&h.to_le_bytes());
            }
        }
    }
    let vertices = terrain.vertices() as usize;
    let heights = Heights {
        bytes: &terrain.heights.0,
        side: vertices,
    };
    let levels = Heights {
        bytes: &base,
        side: vertices,
    };
    let mut standing: Vec<f32> = terrain
        .heights
        .0
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let (cliffs, mut caps, steep, rocks, rock, rocky) =
        cliffs(&heights, &levels, cells, terrain.walls.as_ref(), recipe);
    let (lowered, mut walled) = behind_walls(&mut terrain.heights, &base, vertices, &steep);
    // Where no wall stands the ground is never sheer; the voids fall into the abyss.
    let span = vertices - 1;
    for z in 0..span {
        for x in 0..span {
            if cells.kind.get(z * cells.span + x) == Some(&BlockKind::Void) {
                for (cx, cz) in [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)] {
                    walled[cz * vertices + cx] = true;
                }
            }
        }
    }
    let eased = ease_bare_ground(&mut terrain.heights, &walled, vertices);
    // A rock kit's walls' tops: the ground as it stood, over all the walls' sinking and
    // the easing round it moved.
    ground_tops(
        &mut caps,
        &standing,
        &terrain.heights,
        &base,
        vertices,
        &steep,
        &rocky,
    );
    // What stood on ground the walls' sheets lowered, or the easing moved, follows it.
    for ((h, d), e) in standing.iter_mut().zip(lowered).zip(eased) {
        *h += e - d;
    }
    Shaped {
        cliffs,
        caps,
        rocks,
        surface,
        standing,
        rock,
    }
}

/// The map's ground as the blocks made it: its water levelled and lying under its banks,
/// and ramps' low sides sloping.
fn ground(terrain: &mut TerrainData, cells: &Cells) {
    level_water(terrain);
    soften_ramp_sides(terrain, cells);
}

fn floats(values: impl Iterator<Item = f32>) -> Grid {
    Grid(values.flat_map(f32::to_le_bytes).collect())
}

/// The painted ground (`terrain/paint.grid`, D188) as one weight layer per painted biome
/// layer, by its albedo: `f32` weights 0–1 per paint sample ([`paint::side`]²). The map
/// preview and the grass read these; the terrain reads the weights themselves.
fn painted_layers(terrain: &TerrainData, biome: &BiomeConfig) -> Vec<PaintLayer> {
    let Some(paint) = terrain
        .weights
        .as_ref()
        .and_then(|g| paint::Paint::decode(g, terrain.size).ok())
    else {
        return Vec::new();
    };
    let layers = biome.terrain.ordered();
    let mut out = Vec::new();
    for (k, weights) in paint.layers.iter().enumerate() {
        let Some(layer) = layers.get(k + 1) else {
            continue;
        };
        if weights.iter().all(|&w| w == 0) {
            continue;
        }
        out.push(PaintLayer {
            material: layer.albedo.clone(),
            weights: floats(weights.iter().map(|&w| f32::from(w) / 255.0)),
        });
    }
    out
}

#[cfg(test)]
mod tests;
