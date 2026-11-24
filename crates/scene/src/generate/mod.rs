//! The world made from a map's blocks (D80, D125, D159, D193, D196), the look only: the
//! simulation reads the heights, water and closed cells the blocks made (`Blocks::apply`),
//! never this. Every map is built the same way, a pure function of the map and its biome:
//!
//! - **Water** ([`water`]): shallow and deep water side by side at one level, the surface
//!   reaching in under its banks; soft banks where a lake's or river's curve divides water
//!   from ground with a step lower than a wall (D196).
//! - **Walls** ([`walls`]): every steep drop between levels, by one rule ([`steep`]), as a
//!   sheet straight down, with the biome's rock kit laid along it ([`kit`], D193) or, where no
//!   kit stands, the plain wall and its top in the wall's texture.
//! - **Sinking** ([`sink`]): the drop moves a cell in behind every wall, ground no wall stands
//!   on is never sheer, ramps' low sides slope, and the voids fall into the biome's abyss;
//!   a rock kit's walls' tops are the ground as it stood ([`tops`]).
//! - **Paint**: the painted layers' weights (`terrain/paint.grid`, D188), for the map
//!   preview and the grass.

use canopy_content::map::blocks::{BlockKind, Blocks, LEVEL_HEIGHT};
use canopy_content::map::{PaintLayer, TerrainData, UtcMap, grid::Grid, paint};
use canopy_render::dressing::DressingDesc;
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

/// What the generator made: the map's terrain with its ground, and the walls the renderer
/// draws.
pub struct Generated {
    /// The map's terrain as drawn: its heights sunk behind the walls, its water levelled,
    /// its painted layers' weights.
    pub terrain: TerrainData,
    pub dressing: DressingDesc,
    /// The walls' tops, drawn as the ground ([`canopy_render::terrain::TerrainDesc::caps`]).
    pub caps: WallCaps,
    /// The rock kits' rocks along the walls ([`canopy_render::terrain::TerrainDesc::rocks`]).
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

/// The world made from `map`'s blocks for `biome`: none when the map has no blocks or the
/// biome no `blocks` look, an error when its grids do not decode.
pub fn generate(map: &UtcMap, biome: &BiomeConfig) -> Result<Option<Generated>, String> {
    let terrain = &map.authoring.terrain;
    let (Some(recipe), Some(blocks)) = (biome.blocks.as_ref(), Blocks::of(terrain)) else {
        return Ok(None);
    };
    let blocks = blocks.map_err(|e| format!("blocks: {e}"))?;
    let _span = tracing::info_span!("blocks_generate").entered();
    let side = terrain.vertices() as usize;
    let cells = classify(&blocks, terrain.span() as usize);
    let mut heights = terrain.heights().map_err(|e| e.to_string())?;
    let mut water = terrain.water_heights().map_err(|e| e.to_string())?;
    // The ground as the blocks made it: its water levelled and lying under its banks, and
    // ramps' low sides sloping.
    level_water(&mut water, &heights, side, terrain);
    soften_ramp_sides(&mut heights, side, &cells);
    let banks = soft_banks(
        Heights {
            values: &heights,
            side,
        },
        Heights {
            values: &water,
            side,
        },
        &cells,
        blocks.surface_offsets().as_deref(),
    );
    let shaped = shape(
        Ground {
            heights: &mut heights,
            water: &mut water,
            side,
        },
        terrain.walls.as_ref(),
        &blocks,
        &cells,
        recipe,
        banks.as_deref(),
    );
    let mut out = terrain.clone();
    out.heights = Grid::from_floats(&heights);
    out.water_heights = Grid::from_floats(&water);
    out.paint = painted_layers(terrain, biome);
    Ok(Some(Generated {
        terrain: out,
        dressing: DressingDesc {
            cliffs: shaped.walls.meshes,
        },
        caps: shaped.walls.caps,
        rocks: shaped.walls.rocks,
        surface: shaped.surface,
        standing: shaped.standing,
    }))
}

/// The ground being shaped: heights and water per vertex, `side` a row (the map's halo
/// included).
struct Ground<'a> {
    heights: &'a mut Vec<f32>,
    water: &'a mut Vec<f32>,
    side: usize,
}

/// What [`shape`] made of the ground.
struct Shaped {
    walls: walls::Walls,
    surface: Option<Vec<i16>>,
    standing: Vec<f32>,
}

/// The ground's shape and the walls on it, in one pass from one decision (D159): the
/// abyss, the sculpted surface, the walls and where their rock stands ([`cliffs`]), the
/// drop behind that rock, under its top ([`behind_walls`]), and the ground no wall stands
/// on never sheer ([`ease_bare_ground`]). `painted` is the map's wall paint.
fn shape(
    ground: Ground,
    painted: Option<&Grid>,
    blocks: &Blocks,
    cells: &Cells,
    recipe: &BlockLook,
    banks: Option<&[f32]>,
) -> Shaped {
    let Ground {
        heights,
        water,
        side,
    } = ground;
    abyss(heights, water, blocks, recipe);
    // The sculpted ground (D122) and the soft banks ([`soft_banks`]) over all of it: walls
    // are still found where the levels drop (`base`), and everything stands on the surface.
    let base = heights.clone();
    let mut surface = blocks.surface_offsets();
    if let Some(banks) = banks {
        let offsets = surface.get_or_insert_with(|| vec![0; banks.len()]);
        for (cm, &m) in offsets.iter_mut().zip(banks) {
            *cm = cm.saturating_add((m * 100.0).round() as i16);
        }
    }
    if let Some(offsets) = &surface {
        for (h, &cm) in heights.iter_mut().zip(offsets) {
            if cm != 0 {
                *h += f32::from(cm) / 100.0;
            }
        }
    }
    let mut standing = heights.clone();
    let mut walls = cliffs(
        &Heights {
            values: heights,
            side,
        },
        &Heights {
            values: &base,
            side,
        },
        cells,
        painted,
        recipe,
    );
    let (lowered, mut walled) = behind_walls(heights, &base, side, &walls.steep);
    // Where no wall stands the ground is never sheer; the voids fall into the abyss.
    let span = side - 1;
    for z in 0..span {
        for x in 0..span {
            if cells.kind.get(z * cells.span + x) == Some(&BlockKind::Void) {
                for (cx, cz) in [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)] {
                    walled[cz * side + cx] = true;
                }
            }
        }
    }
    let eased = ease_bare_ground(heights, &walled, side);
    // A rock kit's walls' tops: the ground as it stood, over all the walls' sinking and
    // the easing round it moved.
    ground_tops(
        &mut walls.caps,
        &standing,
        heights,
        &base,
        side,
        &walls.steep,
        &walls.rocky,
    );
    // What stood on ground the walls' sheets lowered, or the easing moved, follows it.
    for ((h, d), e) in standing.iter_mut().zip(lowered).zip(eased) {
        *h += e - d;
    }
    Shaped {
        walls,
        surface,
        standing,
    }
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
            weights: Grid::from_floats(
                &weights
                    .iter()
                    .map(|&w| f32::from(w) / 255.0)
                    .collect::<Vec<_>>(),
            ),
        });
    }
    out
}

#[cfg(test)]
mod tests;
