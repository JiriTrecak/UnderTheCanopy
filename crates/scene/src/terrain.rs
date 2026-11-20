//! The map's committed terrain as a render terrain (old `authoredTerrain`).
//!
//! Layers are the biome's ground layers in order (soil as the base, grass, dirt, waterbed,
//! stones, rock, then the extras), each weighted by the map's painted weights (D188,
//! `terrain/paint.grid`); the base takes what the others leave, as Unreal's landscape
//! layers share a sample. Two layers follow the water: the waterbed is full under it
//! (from 5 cm under the water to 25 cm under, the other layers giving way), and grass fades
//! out within 0.2 above it. Foliage and trees add grass round them (`groundCover`).

use canopy_content::{
    assets::landscape::{AssetKind, LandscapeAsset},
    map::{MAP_HALO, UtcMap, paint::Paint},
};
use canopy_render::{
    environment::{BiomeConfig, TREE_COVER_RADIUS},
    terrain::{LayerKind, PAINT_PER_CELL, TerrainDesc, TerrainLayer},
    water::WaterDesc,
};
use std::collections::BTreeMap;

/// Built-in layer channels.
const SOIL: usize = 0;
const GRASS: usize = 1;
const WATERBED: usize = 3;

/// How deep under the water the waterbed starts taking the ground, and over how much
/// more it takes it whole, metres.
const WET_FROM: f32 = 0.05;
const WET_SPAN: f32 = 0.2;

/// Pack entry of a terrain material's packed tile (`data.bin`, `data_2.bin`, …).
pub fn tile_entry(asset: &str, index: u32) -> String {
    if index <= 1 {
        format!("{asset}/data.bin")
    } else {
        format!("{asset}/data_{index}.bin")
    }
}

/// Bilinear read of a vertex grid (`side²`, row index z) at paint sample (`i`, `j`).
fn at_sample(grid: &[f32], side: usize, i: usize, j: usize) -> f32 {
    let per = PAINT_PER_CELL as usize;
    let (x0, z0) = (i / per, j / per);
    let (x1, z1) = ((x0 + 1).min(side - 1), (z0 + 1).min(side - 1));
    let (tx, tz) = ((i % per) as f32 / per as f32, (j % per) as f32 / per as f32);
    let v = |x: usize, z: usize| grid[z * side + x];
    let top = v(x0, z0) + (v(x1, z0) - v(x0, z0)) * tx;
    let bottom = v(x0, z1) + (v(x1, z1) - v(x0, z1)) * tx;
    top + (bottom - top) * tz
}

/// The layers' weights (`layers` of them, `paint_side²` each, 0–255): the map's paint,
/// the waterbed raised under the water (the others giving way), grass faded out by it and
/// raised by `cover` (grass coverage per vertex from foliage and trees).
pub fn layer_weights(
    paint: &Paint,
    layers: usize,
    heights: &[f32],
    water: &[f32],
    cover: &[f32],
    vertices: usize,
) -> Vec<Vec<u8>> {
    let side = paint.side;
    let mut out: Vec<Vec<u8>> = (0..layers)
        .map(|c| match c {
            SOIL => vec![0; side * side],
            c => paint
                .layers
                .get(c - 1)
                .cloned()
                .unwrap_or_else(|| vec![0; side * side]),
        })
        .collect();
    for j in 0..side {
        for i in 0..side {
            let k = j * side + i;
            let ground = at_sample(heights, vertices, i, j);
            let surface = at_sample(water, vertices, i, j);
            if layers > GRASS {
                let dry = ((ground - surface) / 0.2).clamp(0.0, 1.0);
                let grass =
                    (f32::from(out[GRASS][k]) / 255.0).max(at_sample(cover, vertices, i, j));
                out[GRASS][k] = (grass * dry * 255.0).round() as u8;
            }
            // Wet ground only: a bank level with the water (a river's own surface reaches a
            // metre past its cells, D191) stays as painted.
            let under = ((surface - ground - WET_FROM) / WET_SPAN).clamp(0.0, 1.0);
            if layers > WATERBED && under > 0.0 {
                let bed = (f32::from(out[WATERBED][k]) / 255.0).max(under);
                for (c, layer) in out.iter_mut().enumerate().skip(1) {
                    if c != WATERBED {
                        layer[k] = (f32::from(layer[k]) * (1.0 - under)).round() as u8;
                    }
                }
                out[WATERBED][k] = (bed * 255.0).round() as u8;
            }
        }
    }
    out
}

/// A catalogue water profile as the renderer draws it: Unreal's Single Layer Water (D182).
pub fn water_profile(water: &canopy_content::assets::landscape::WaterProfile) -> WaterDesc {
    let u = &water.unreal;
    let v3 = |v: [f64; 3]| v.map(|x| x as f32);
    let unreal = canopy_render::water::UnrealWater {
        absorption: v3(u.absorption),
        scattering: v3(u.scattering),
        anisotropy: u.anisotropy as f32,
        refraction_near: u.refraction_near as f32,
        refraction_far: u.refraction_far as f32,
        refraction_distance: u.refraction_distance as f32,
        roughness: u.roughness as f32,
        fresnel_roughness: u.fresnel_roughness as f32,
        specular: u.specular as f32,
        ripples: u.ripples.clone(),
        ripple_near: u.ripple_near as f32,
        ripple_far: u.ripple_far as f32,
        ripple_far_start: u.ripple_far_start as f32,
        ripple_far_length: u.ripple_far_length as f32,
        ripple_strength: u.ripple_strength as f32,
        distant_strength: u.distant_strength.map(|x| x as f32),
        distant_power: u.distant_power as f32,
        ripple_speed: u.ripple_speed as f32,
        bend: u.bend as f32,
        glow: u
            .glow
            .as_ref()
            .and_then(|g| {
                let c = canopy_content::assets::scenery_look::linear_color(&g.color)?;
                let i = g.intensity as f32;
                Some([c[0] * i, c[1] * i, c[2] * i, g.depth as f32])
            })
            .unwrap_or([0.0, 0.0, 0.0, 1.0]),
    };
    WaterDesc {
        unreal,
        flow: Vec::new(),
    }
}

/// The voids of `data`'s blocks over the ground `heights` (the generator's), in the
/// biome's abyss; `None` without a void.
pub fn abyss(
    data: &canopy_content::map::TerrainData,
    heights: &[f32],
    biome: &BiomeConfig,
) -> Option<canopy_render::terrain::TerrainAbyss> {
    let blocks = canopy_content::map::blocks::Blocks::of(data)?.ok()?;
    let found = blocks.abyss(heights)?;
    let look = biome.blocks.as_ref().map(|b| b.abyss).unwrap_or_default();
    Some(canopy_render::terrain::TerrainAbyss {
        void: (0..found.state.len())
            .map(|i| f32::from(u8::from(found.void(i))))
            .collect(),
        rim: found.rim,
        color: look.color.linear().to_array(),
        fade: look.fade,
    })
}

/// The share of grass kept off the biome's grass soil (D127).
const SOIL_FLOOR: f32 = 0.4;

/// The weight per vertex (`side²`, 0–1) of the biome's grass soil (its `terrain.grass`
/// layer) the map paints; none when it paints none.
fn soil_weight(map: &UtcMap, side: usize) -> Option<Vec<f32>> {
    let data = &map.authoring.terrain;
    let paint = Paint::decode(data.weights.as_ref()?, data.size).ok()?;
    let grass = paint.layers.get(GRASS - 1)?;
    let per = PAINT_PER_CELL as usize;
    Some(
        (0..side * side)
            .map(|v| f32::from(grass[(v / side) * per * paint.side + (v % side) * per]) / 255.0)
            .collect(),
    )
}

/// The grass `map` paints cell by cell (`terrain/grass-cover.grid`, D127) in its biome's
/// kinds, standing on `standing` (the ground before the walls sink behind them; the map's
/// own heights when absent): flat at a cell's highest corner where its ground sank (a
/// wall's top covers it), none where water stands (thinning to none at the waterline).
/// None when nothing grows.
pub fn grass(
    map: &UtcMap,
    standing: Option<&[f32]>,
    lips: &[crate::generate::Lip],
    biome: &BiomeConfig,
) -> Option<canopy_render::terrain::grass::GrassDesc> {
    use canopy_render::terrain::grass::{FLAT, KIND_MASK};
    let data = &map.authoring.terrain;
    let cover = data.grass_cover.as_ref()?;
    let span = data.span() as usize;
    let side = span + 1;
    let kinds = biome.grass.len();
    if kinds == 0 || cover.0.len() != span * span {
        return None;
    }
    let read = |bytes: &[u8]| -> Option<Vec<f32>> {
        (bytes.len() == side * side * 4).then(|| {
            bytes
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect()
        })
    };
    let drawn = read(&data.heights.0)?;
    let water = read(&data.water_heights.0)?;
    let heights = standing
        .filter(|s| s.len() == side * side)
        .map_or_else(|| drawn.clone(), <[f32]>::to_vec);
    let corners = |i: usize| {
        let (x, z) = (i % span, i / span);
        [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)].map(|(x, z)| z * side + x)
    };
    // Water stands over a vertex; a cell is under water when every corner is. A cell the
    // waterline crosses keeps its grass, thinning to none at its wet corners, so the grass
    // ends along the water's own curve (D196), not along the cells.
    let drowned = |c: usize| water[c] > heights[c] + 0.02;
    let wet = |i: usize| corners(i).iter().all(|&c| drowned(c));
    let painted: Vec<u8> = (0..span * span)
        .map(|i| {
            let kind = cover.0[i] & KIND_MASK;
            if kind == 0 || usize::from(kind) > kinds || wet(i) {
                0
            } else {
                kind
            }
        })
        .collect();
    if painted.iter().all(|&k| k == 0) {
        return None;
    }
    // Grass fades over a few metres round what is painted (its share per vertex), and
    // the cells it fades into grow the nearest painted kind; at a drop (a cell a metre or
    // more below a painted neighbour) or water it stays full to the edge.
    let top = |i: usize| {
        corners(i)
            .iter()
            .map(|&c| heights[c])
            .fold(f32::MIN, f32::max)
    };
    let ends: Vec<bool> = (0..span * span)
        .map(|i| {
            if painted[i] != 0 {
                return false;
            }
            if wet(i) {
                return true;
            }
            let (x, z) = ((i % span) as isize, (i / span) as isize);
            let own = top(i);
            (-1..=1).any(|dz| {
                (-1..=1).any(|dx| {
                    let (nx, nz) = (x + dx, z + dz);
                    nx >= 0
                        && nz >= 0
                        && (nx as usize) < span
                        && (nz as usize) < span
                        && painted[nz as usize * span + nx as usize] != 0
                        && top(nz as usize * span + nx as usize) > own + 1.0
                })
            })
        })
        .collect();
    let (mut cells, mut weight) = canopy_render::terrain::grass::fade(&painted, &ends, span);
    // Where the map paints the biome's grass soil, the blades follow its fading weight too
    // (thinning with the olive soil into the sand); off it they keep a sparse share, so
    // grass painted on bare ground still shows.
    if let Some(soil) = soil_weight(map, side) {
        for (w, s) in weight.iter_mut().zip(soil) {
            *w = (f32::from(*w) * (SOIL_FLOOR + (1.0 - SOIL_FLOOR) * s)).round() as u8;
        }
    }
    clear_lips(&mut weight, lips, side);
    for (c, w) in weight.iter_mut().enumerate() {
        if drowned(c) {
            *w = 0;
        }
    }
    for (i, cell) in cells.iter_mut().enumerate() {
        if *cell == 0 {
            continue;
        }
        if wet(i) {
            *cell = 0;
        } else if corners(i).iter().any(|&c| drawn[c] < heights[c] - 0.01) {
            *cell |= FLAT;
        }
    }
    Some(canopy_render::terrain::grass::GrassDesc {
        cells,
        weight,
        heights,
        kinds: biome.grass.clone(),
    })
}

/// Grass painted behind an edge kit pieces stand on grows over their tops (they take the
/// cells' paint too), thinning out towards the lip: none within half a metre of the edge,
/// full a metre further in.
fn clear_lips(weight: &mut [u8], lips: &[crate::generate::Lip], side: usize) {
    let halo = MAP_HALO as f32;
    for lip in lips {
        for i in lip.vertices(lip.reach, side) {
            let p = glam::Vec2::new((i % side) as f32 - halo, (i / side) as f32 - halo);
            let back = (lip.a - p).dot(lip.down);
            let keep = ((back - LIP_BARE) / 1.0).clamp(0.0, 1.0);
            let keep = keep * keep * (3.0 - 2.0 * keep);
            weight[i] = (f32::from(weight[i]) * keep).round() as u8;
        }
    }
}

/// How far behind a kit's edge no grass grows, metres.
const LIP_BARE: f32 = 0.5;

/// Builds the render terrain and its water (D182: Single Layer Water, the map's chosen
/// profile or else its biome's). `standing`: the ground before the walls sank behind
/// their rock (the generator's, [`crate::generate::Generated::standing`]), which tells wet
/// ground from dry; the map's own heights when absent.
pub fn build(
    map: &UtcMap,
    landscape: &[LandscapeAsset],
    biome: &BiomeConfig,
    standing: Option<&[f32]>,
) -> Result<(TerrainDesc, WaterDesc), String> {
    let _span = tracing::info_span!("scene_terrain").entered();
    let data = &map.authoring.terrain;
    let decoded = data.decode().map_err(|e| e.to_string())?;
    let span = decoded.span;
    let w = decoded.vertices as usize;
    let origin = -(MAP_HALO as f32);
    let catalogue: BTreeMap<&str, &LandscapeAsset> =
        landscape.iter().map(|a| (a.id.as_str(), a)).collect();
    let fixed = biome.terrain.ordered();

    // Grass coverage round foliage and trees.
    let mut cover = vec![0.0f32; w * w];
    let ground_cover = biome.ground_cover;
    for object in map.authoring.objects.iter().filter(|o| o.visible) {
        let tree = match catalogue.get(object.asset.as_str()).map(|a| a.kind) {
            Some(AssetKind::Tree) => true,
            Some(AssetKind::Foliage) => false,
            _ => continue,
        };
        let scale = object.scale as f32;
        let radius = if tree {
            TREE_COVER_RADIUS
        } else {
            ground_cover.radius
        } * scale;
        if radius <= 0.0 {
            continue;
        }
        let (ox, oz) = (object.x as f32, object.z as f32);
        let x0 = ((ox - radius - origin).floor().max(0.0)) as usize;
        let x1 = ((ox + radius - origin).ceil().max(0.0) as usize).min(w - 1);
        let z0 = ((oz - radius - origin).floor().max(0.0)) as usize;
        let z1 = ((oz + radius - origin).ceil().max(0.0) as usize).min(w - 1);
        for z in z0..=z1 {
            for x in x0..=x1 {
                let d =
                    ((origin + x as f32 - ox).powi(2) + (origin + z as f32 - oz).powi(2)).sqrt();
                if d < radius {
                    let i = z * w + x;
                    cover[i] = cover[i].max(ground_cover.strength * (1.0 - d / radius));
                }
            }
        }
    }

    let paint = data
        .weights
        .as_ref()
        .and_then(|g| Paint::decode(g, data.size).ok())
        .unwrap_or_else(|| Paint::empty(data.size, 0));
    // A wall's top sinks behind its rock to the foot (the wall's cap covers it): it is no
    // waterbed for that, so the water is told from the ground as it stood.
    let ground = standing
        .filter(|s| s.len() == decoded.heights.len())
        .unwrap_or(&decoded.heights);
    let mut masks = layer_weights(
        &paint,
        fixed.len(),
        ground,
        &decoded.water_heights,
        &cover,
        w,
    );
    let layers = fixed
        .iter()
        .enumerate()
        .map(|(c, layer)| TerrainLayer {
            kind: if c == SOIL {
                LayerKind::Base {
                    tiling: layer.tiling,
                }
            } else {
                LayerKind::Tiled {
                    tiling: layer.tiling,
                    blend: layer.blend,
                    edge: layer.edge,
                    breakup: layer.breakup,
                }
            },
            albedo: tile_entry(&layer.albedo, 1),
            normal: tile_entry(&layer.normal, 1),
            tint: layer.tint.linear().to_array(),
            frame: layer.frame(),
            mask: std::mem::take(&mut masks[c]),
        })
        .collect();

    // The map's chosen water (D171), else its biome's.
    let chosen = map
        .landscape
        .as_ref()
        .and_then(|l| l.environment.water.as_deref())
        .unwrap_or(&biome.water);
    let mut water = catalogue
        .get(chosen)
        .and_then(|a| a.water.as_ref())
        .map(water_profile)
        .ok_or_else(|| format!("map water: {chosen} is not a catalogue water profile"))?;
    // Rivers flow (D191); older maps' flow bytes stay undrawn (D182).
    if !data.curves.rivers.is_empty() {
        water.flow = data.water_flow.0.clone();
    }
    let abyss = abyss(data, &decoded.heights, biome);
    let terrain = TerrainDesc {
        abyss,
        caps: None,
        rocks: None,
        grass: None,
        lit: None,
        walkable: None,
        picture: false,
        span,
        origin,
        heights: decoded.heights,
        water: decoded.water_heights,
        layers,
        shade: decoded.shade,
        overlay: decoded
            .overlay
            .as_ref()
            .map(|o| canopy_render::terrain::TerrainOverlay {
                texture: format!("{}/image.png", o.asset),
                rect: [o.x as f32, o.z as f32, o.width as f32, o.height as f32],
            }),
    };
    Ok((terrain, water))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_waterbed_takes_the_ground_under_water_and_grass_keeps_off_it() {
        // 2 × 2 cells: vertices 3 per side, samples 5.
        let vertices = 3;
        let heights = vec![1.0; 9];
        let mut water = vec![-17.0; 9];
        // The far column of vertices under water.
        for z in 0..3 {
            water[z * 3 + 2] = 2.0;
        }
        let mut paint = Paint {
            side: 5,
            layers: vec![vec![200; 25], vec![100; 25]],
        };
        paint.ensure(3);
        let cover = vec![0.0; 9];
        let w = layer_weights(&paint, 4, &heights, &water, &cover, vertices);
        // Dry: as painted.
        assert_eq!(w[GRASS][0], 200);
        assert_eq!(w[2][0], 100);
        assert_eq!(w[WATERBED][0], 0);
        // Under water: the bed whole, the others gone.
        assert_eq!(w[WATERBED][4], 255);
        assert_eq!(w[GRASS][4], 0);
        assert_eq!(w[2][4], 0);
    }
}
