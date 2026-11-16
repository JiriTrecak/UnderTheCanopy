//! The map's committed terrain as a render terrain (old `authoredTerrain`).
//!
//! Layers, in compositing order: the biome's six built-in layers (soil as the base,
//! grass, dirt, waterbed, stones, rock), then the map's painted catalogue materials
//! (atlas grounds in paint order, then cliffs). Vertex weights follow the old rules:
//!
//! - every non-cliff paint erases what lies under it by its weight (grass, dirt, stones,
//!   rock, waterbed and the other atlas grounds), cliffs only compete with cliffs;
//! - grass fades out within 0.2 above the water, the waterbed starts 0.1 above the
//!   water and is full 0.1 below, rock follows the rock coverage (a slope
//!   paints nothing: drops are walls, D125);
//! - atlas cells get a corner code from the weights at their four corners, and the
//!   lowest material of a cell the atlas grounds cover completely draws a full tile.

use canopy_content::{
    assets::landscape::{AssetKind, LandscapeAsset, Projection, Shading},
    map::{
        MAP_HALO, UtcMap,
        blocks::{BlockKind, Blocks},
    },
};
use canopy_render::{
    environment::{BiomeConfig, Hex, TREE_COVER_RADIUS},
    terrain::{EdgeSheet, LayerKind, Surroundings, TerrainDesc, TerrainLayer, TextureGrid},
    water::{Calm, DEFAULT_WAVES, WaterDesc, WaterProfile, WaterWaves},
};
use std::collections::BTreeMap;

/// Built-in layer channels.
const SOIL: usize = 0;
const GRASS: usize = 1;
const DIRT: usize = 2;
const WATERBED: usize = 3;
const STONES: usize = 4;
const ROCK: usize = 5;
const FIXED: usize = 6;

/// Pack entry of a terrain material's packed tile (`data.bin`, `data_2.bin`, …).
pub fn tile_entry(asset: &str, index: u32) -> String {
    if index <= 1 {
        format!("{asset}/data.bin")
    } else {
        format!("{asset}/data_{index}.bin")
    }
}

fn round_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The vertex grids weights are computed from (`vertices²` each).
pub struct Grids<'a> {
    pub vertices: usize,
    pub heights: &'a [f32],
    pub water: &'a [f32],
    pub grass: &'a [f32],
    pub rock: &'a [f32],
    /// Vertices under a thin sheet of water, which lies on the painted ground: no
    /// waterbed of their own. Empty for none.
    pub sheet: &'a [bool],
}

/// Which layer a paint layer feeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// A built-in layer (grass, dirt, waterbed, stones, rock).
    Fixed(usize),
    /// A catalogue material: index into the custom layers.
    Custom(usize),
    /// Not drawn.
    Ignored,
}

pub struct PaintWeights<'a> {
    pub channel: Channel,
    pub weights: &'a [f32],
}

/// Vertex weights (0–255) of the six built-in layers, the biome's `extras` extra ones
/// (fed only by paint) and the custom ones (`cliffs[k]` says whether custom layer `k` is
/// a cliff), from the paint layers in order. Later paint takes its share from the layers
/// painted before it, except from a layer that fades (`soft[c]`, a built-in or extra
/// layer with a `fade`, D125): its weight is its own coverage and stays under later
/// paint, which the shader lays over it (D147). Taking a share from it as well left
/// neither layer whole where two soft edges cross, and the base ground showed through.
pub fn vertex_weights(
    g: &Grids<'_>,
    paints: &[PaintWeights<'_>],
    extras: usize,
    cliffs: &[bool],
    soft: &[bool],
) -> Vec<Vec<u8>> {
    let keeps = |c: usize| soft.get(c).copied().unwrap_or(false);
    let w = g.vertices;
    let n = w * w;
    let mut masks = vec![vec![0u8; n]; FIXED + extras + cliffs.len()];
    let mut extra = vec![0f32; extras];
    let mut custom = vec![0f32; cliffs.len()];
    // One vertex index addresses every grid and mask.
    #[allow(clippy::needless_range_loop)]
    for i in 0..n {
        let mut grass = g.grass[i];
        let mut rock = g.rock[i];
        let (mut road, mut stones, mut bed) = (0.0f32, 0.0f32, 0.0f32);
        custom.iter_mut().for_each(|c| *c = 0.0);
        extra.iter_mut().for_each(|e| *e = 0.0);
        for paint in paints {
            let weight = paint.weights[i];
            if weight <= 0.0 || paint.channel == Channel::Ignored {
                continue;
            }
            let slot = match paint.channel {
                Channel::Custom(k) => Some(k),
                _ => None,
            };
            let cliff = slot.is_some_and(|k| cliffs[k]);
            if !cliff {
                // Its own channel gains its weight; the others give up as much, but for
                // a soft one.
                let lay = |value: f32, c: usize| {
                    if paint.channel == Channel::Fixed(c) {
                        value * (1.0 - weight) + weight
                    } else if keeps(c) {
                        value
                    } else {
                        value * (1.0 - weight)
                    }
                };
                grass = lay(grass, GRASS);
                road = lay(road, DIRT);
                stones = lay(stones, STONES);
                rock = lay(rock, ROCK);
                bed = lay(bed, WATERBED);
                for (e, value) in extra.iter_mut().enumerate() {
                    *value = lay(*value, FIXED + e);
                }
            }
            for (k, value) in custom.iter_mut().enumerate() {
                if cliffs[k] != cliff {
                    continue;
                }
                let target = if Some(k) == slot { 255.0 * weight } else { 0.0 };
                *value = (*value * (1.0 - weight) + target).round();
            }
        }
        let ground = g.heights[i];
        let water = g.water[i];
        masks[SOIL][i] = 255;
        masks[GRASS][i] = round_u8(grass * ((ground - water) / 0.2).clamp(0.0, 1.0));
        masks[DIRT][i] = round_u8(road);
        let under = if g.sheet.get(i).copied().unwrap_or(false) {
            0.0
        } else {
            (water - ground + 0.1) * 5.0
        };
        masks[WATERBED][i] = round_u8(under.max(bed).clamp(0.0, 1.0));
        masks[STONES][i] = round_u8(stones);
        masks[ROCK][i] = round_u8(rock);
        for (e, value) in extra.iter().enumerate() {
            masks[FIXED + e][i] = round_u8(*value);
        }
        for (k, value) in custom.iter().enumerate() {
            masks[FIXED + extras + k][i] = value.clamp(0.0, 255.0) as u8;
        }
    }
    masks
}

/// Corner codes of each texture cell for every non-cliff custom layer: bit `c` when the
/// weight at corner `c` (NW, NE, SW, SE) reaches half, and 16 on the lowest layer
/// present when the layers together cover the whole cell.
pub fn atlas_codes(
    custom: &[Vec<u8>],
    cliffs: &[bool],
    w: usize,
    layout: &canopy_content::map::TextureLayout,
    origin: f32,
) -> Vec<Vec<u8>> {
    let cells = [layout.cells[0] as usize, layout.cells[1] as usize];
    let bilinear = |mask: &[u8], mx: f64, mz: f64| -> f32 {
        let fx = mx.clamp(0.0, (w - 1) as f64);
        let fz = mz.clamp(0.0, (w - 1) as f64);
        let (x0, z0) = (fx.floor() as usize, fz.floor() as usize);
        let (x1, z1) = ((x0 + 1).min(w - 1), (z0 + 1).min(w - 1));
        let (tx, tz) = ((fx - x0 as f64) as f32, (fz - z0 as f64) as f32);
        let at = |x: usize, z: usize| f32::from(mask[z * w + x]);
        let top = at(x0, z0) + (at(x1, z0) - at(x0, z0)) * tx;
        let bottom = at(x0, z1) + (at(x1, z1) - at(x0, z1)) * tx;
        top + (bottom - top) * tz
    };
    let atlas_layers: Vec<usize> = (0..cliffs.len()).filter(|&k| !cliffs[k]).collect();
    let mut codes = vec![vec![0u8; cells[0] * cells[1]]; cliffs.len()];
    let mask_origin = f64::from(origin);
    for cz in 0..cells[1] {
        for cx in 0..cells[0] {
            let cell = cz * cells[0] + cx;
            let mut totals = [0f32; 4];
            for &k in &atlas_layers {
                let mut bits = 0u8;
                for (c, total) in totals.iter_mut().enumerate() {
                    let mx = layout.start[0] - mask_origin + (cx + c % 2) as f64 * layout.cell_size;
                    let mz = layout.start[1] - mask_origin + (cz + c / 2) as f64 * layout.cell_size;
                    let v = bilinear(&custom[k], mx, mz);
                    *total += v;
                    if v >= 127.5 {
                        bits |= 1 << c;
                    }
                }
                codes[k][cell] = bits;
            }
            if totals.iter().all(|&t| t >= 254.0)
                && let Some(&k) = atlas_layers.iter().find(|&&k| codes[k][cell] != 0)
            {
                codes[k][cell] |= 16;
            }
        }
    }
    codes
}

/// What a painted material becomes.
struct Painted<'a> {
    asset: &'a LandscapeAsset,
    cliff: bool,
}

/// A catalogue water profile as the renderer draws it (linear colours; old
/// `DEFAULT_WATER_WAVES` when it declares no swells).
/// Unreal's Single Layer Water as the renderer takes it (D182).
fn unreal_water(
    u: &canopy_content::assets::landscape::UnrealWater,
) -> canopy_render::water::UnrealWater {
    let v3 = |v: [f64; 3]| v.map(|x| x as f32);
    canopy_render::water::UnrealWater {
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
    }
}

pub fn water_profile(
    water: &canopy_content::assets::landscape::WaterProfile,
) -> Result<WaterProfile, String> {
    let color = |hex: &str| {
        let text = format!("\"{hex}\"");
        serde_json::from_str::<Hex>(&text)
            .map(|h| h.linear().to_array())
            .map_err(|e| e.to_string())
    };
    // `calm` scales the fine fields, written for its middle, and brings the wind (D171).
    let calm = water.calm.map_or(Calm::NONE, |c| Calm::of(c as f32));
    let mut waves = water.waves.as_ref().map_or(DEFAULT_WAVES, |w| WaterWaves {
        height: w.height as f32,
        length: w.length as f32,
        speed: w.speed as f32,
        depth_start: w.depth_start as f32,
        depth_end: w.depth_end as f32,
        shallow_strength: w.shallow_strength as f32,
        shore_width: w.shore_width as f32,
        crest_strength: w.crest_strength as f32,
    });
    waves.height *= calm.swell;
    Ok(WaterProfile {
        shallow: color(&water.shallow_color)?,
        deep: color(&water.deep_color)?,
        clarity: water.clarity as f32,
        ripple_scale: water.ripple_scale as f32,
        ripple_strength: water.ripple_strength as f32 * calm.ripples,
        foam_strength: water.foam_strength as f32,
        reflection_strength: water.reflection_strength as f32,
        caustic_strength: water.caustic_strength as f32,
        caustic_color: match &water.caustic_color {
            Some(hex) => Some(color(hex)?),
            None => None,
        },
        cloud_strength: water.cloud_strength as f32,
        flow_speed: water.flow_speed as f32,
        glint: water.glint.unwrap_or(0.0) as f32,
        waves,
        ice: match &water.ice {
            Some(ice) => canopy_render::water::WaterIce {
                width: ice.width as f32,
                floes: ice.floes as f32,
                cracks: ice.cracks as f32,
                color: color(&ice.color)?,
            },
            None => Default::default(),
        },
        sky: match &water.sky {
            Some(sky) => Some(canopy_render::water::WaterSky {
                zenith: color(&sky.zenith)?,
                horizon: color(&sky.horizon)?,
                clouds: sky.clouds.clamp(0.0, 1.0) as f32,
            }),
            None => None,
        },
        bank: match &water.bank_color {
            Some(hex) => color(hex)?,
            None => canopy_render::water::DEFAULT_BANK,
        },
        foam: match &water.foam_color {
            Some(hex) => color(hex)?,
            None => canopy_render::water::DEFAULT_FOAM,
        },
        motes: water.motes.unwrap_or(0.0).clamp(0.0, 1.0) as f32,
        patches: water.patches.unwrap_or(0.0).clamp(0.0, 1.0) as f32,
        wind: calm.wind,
    })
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
/// layer) the generated `map` paints, faded as the layer fades; none when it paints none.
fn soil_weight(map: &UtcMap, biome: &BiomeConfig, side: usize) -> Option<Vec<f32>> {
    let layers = biome.terrain.ordered();
    let grass = layers.get(GRASS)?;
    let paint = map
        .authoring
        .terrain
        .paint
        .iter()
        .find(|p| p.material == grass.albedo)?;
    let bytes = &paint.weights.0;
    (bytes.len() == side * side * 4).then(|| {
        bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]).clamp(0.0, 1.0))
            .collect()
    })
}

/// The grass `map` paints cell by cell (`terrain/grass-cover.grid`, D127) in its biome's
/// kinds, standing on `standing` (the ground before the walls sink behind them; the map's
/// own heights when absent): flat at a cell's highest corner where its ground sank (a
/// wall's top covers it), none where water stands. None when nothing grows.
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
    let wet = |i: usize| corners(i).iter().any(|&c| water[c] > heights[c] + 0.02);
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
    if let Some(soil) = soil_weight(map, biome, side) {
        for (w, s) in weight.iter_mut().zip(soil) {
            *w = (f32::from(*w) * (SOIL_FLOOR + (1.0 - SOIL_FLOOR) * s)).round() as u8;
        }
    }
    clear_lips(&mut weight, lips, side);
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

/// Builds the render terrain and its water: slot 0 is the water the map chooses
/// (`landscape.environment.water`, D171) or else its biome's, slots 1… the map's own
/// (`waterProfiles`), cells keep their committed flow (old `waterSurface`).
pub fn build(
    map: &UtcMap,
    landscape: &[LandscapeAsset],
    biome: &BiomeConfig,
) -> Result<(TerrainDesc, WaterDesc), String> {
    let _span = tracing::info_span!("scene_terrain").entered();
    let data = &map.authoring.terrain;
    let decoded = data.decode().map_err(|e| e.to_string())?;
    let span = decoded.span;
    let w = decoded.vertices as usize;
    let origin = -(MAP_HALO as f32);
    let catalogue: BTreeMap<&str, &LandscapeAsset> =
        landscape.iter().map(|a| (a.id.as_str(), a)).collect();

    // Built-in layers, and which painted materials are one of them.
    let fixed = biome.terrain.ordered();
    let fixed_channel = |material: &str| {
        fixed
            .iter()
            .position(|l| l.albedo == material)
            .filter(|&c| c != SOIL)
    };

    // Painted catalogue materials: non-cliffs in paint order, then cliffs.
    let mut painted: Vec<Painted> = Vec::new();
    let mut channel_of: Vec<Option<usize>> = Vec::with_capacity(decoded.paint.len());
    for paint in &decoded.paint {
        if let Some(c) = fixed_channel(&paint.material) {
            channel_of.push(Some(c));
            continue;
        }
        match catalogue
            .get(paint.material.as_str())
            .filter(|a| a.terrain.is_some())
        {
            Some(asset) => {
                let cliff = matches!(
                    asset.terrain.as_ref().and_then(|t| t.projection.as_ref()),
                    Some(Projection::Cliff { .. })
                );
                painted.push(Painted { asset, cliff });
                channel_of.push(None);
            }
            None => {
                tracing::warn!(material = %paint.material, "painted material has no ground texture; left out");
                channel_of.push(Some(usize::MAX));
            }
        }
    }
    let mut order: Vec<usize> = (0..painted.len()).collect();
    order.sort_by_key(|&i| painted[i].cliff);
    // Paint index → custom slot (index into `order`).
    let mut custom_slot = vec![usize::MAX; decoded.paint.len()];
    {
        let mut k = 0;
        for (p, channel) in channel_of.iter().enumerate() {
            if channel.is_none() {
                custom_slot[p] = order.iter().position(|&o| o == k).expect("ordered");
                k += 1;
            }
        }
    }
    let customs: Vec<&Painted> = order.iter().map(|&i| &painted[i]).collect();

    // Grass coverage plus ground cover around foliage and trees.
    let mut grass_cover = decoded.grass.clone();
    let cover = biome.ground_cover;
    let kinds: BTreeMap<&str, AssetKind> =
        landscape.iter().map(|a| (a.id.as_str(), a.kind)).collect();
    for object in map.authoring.objects.iter().filter(|o| o.visible) {
        let tree = match kinds.get(object.asset.as_str()) {
            Some(AssetKind::Tree) => true,
            Some(AssetKind::Foliage) => false,
            _ => continue,
        };
        let scale = object.scale as f32;
        let radius = if tree {
            TREE_COVER_RADIUS
        } else {
            cover.radius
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
                let i = z * w + x;
                if decoded.heights[i] < decoded.water_heights[i] + 0.15 {
                    continue;
                }
                let d =
                    ((origin + x as f32 - ox).powi(2) + (origin + z as f32 - oz).powi(2)).sqrt();
                if d < radius {
                    let weight = cover.strength * (1.0 - d / radius);
                    grass_cover[i] = grass_cover[i].max(weight);
                }
            }
        }
    }

    let paints: Vec<PaintWeights> = decoded
        .paint
        .iter()
        .enumerate()
        .map(|(p, paint)| PaintWeights {
            channel: match channel_of[p] {
                Some(usize::MAX) => Channel::Ignored,
                Some(c) => Channel::Fixed(c),
                None => Channel::Custom(custom_slot[p]),
            },
            weights: &paint.weights,
        })
        .collect();
    let cliffs: Vec<bool> = customs.iter().map(|c| c.cliff).collect();
    // A biome with a water of its own for painted shallows: they are a thin sheet over
    // the ground painted there.
    let shallows = biome.shallow_water.as_ref().and_then(|_| {
        let blocks = Blocks::of(data)?.ok()?;
        Some(crate::generate::classify(&blocks, span as usize))
    });
    let sheet: Vec<bool> = shallows.as_ref().map_or_else(Vec::new, |cells| {
        (0..w * w)
            .map(|i| {
                cells.by(i % w, i / w, |k| k == BlockKind::Shallow)
                    && !cells.by(i % w, i / w, |k| k == BlockKind::Deep)
            })
            .collect()
    });
    let grids = Grids {
        vertices: w,
        heights: &decoded.heights,
        water: &decoded.water_heights,
        grass: &grass_cover,
        rock: &decoded.rock,
        sheet: &sheet,
    };
    let extras = fixed.len() - FIXED;
    let soft: Vec<bool> = fixed.iter().map(|l| l.fade > 0.0).collect();
    let mut masks = vertex_weights(&grids, &paints, extras, &cliffs, &soft);
    let layout = decoded.texture;
    let codes = atlas_codes(&masks[FIXED + extras..], &cliffs, w, &layout, origin);

    let mut layers = Vec::with_capacity(fixed.len() + customs.len());
    for (c, layer) in fixed.iter().enumerate() {
        let kind = if c == SOIL {
            LayerKind::Base {
                tiling: layer.tiling,
            }
        } else {
            LayerKind::Tiled {
                tiling: layer.tiling,
                blend: layer.blend,
                edge: layer.edge,
                breakup: layer.breakup,
                fade: layer.fade,
            }
        };
        // Painted edges: the layer's corner codes on the texture cells, from its weights.
        let (cells, edges) = match &layer.edges {
            Some(edges) if c != SOIL => {
                let codes = atlas_codes(
                    std::slice::from_ref(&masks[c]),
                    &[false],
                    w,
                    &layout,
                    origin,
                );
                (
                    codes[0].iter().map(|&code| [code, 0]).collect(),
                    Some(EdgeSheet {
                        sheet: tile_entry(&edges.sheet, 1),
                        height: edges.height,
                        shadow: edges.shadow,
                    }),
                )
            }
            _ => (Vec::new(), None),
        };
        layers.push(TerrainLayer {
            kind,
            albedo: tile_entry(&layer.albedo, 1),
            normal: tile_entry(&layer.normal, 1),
            occlusion: None,
            tint: layer.tint.linear().to_array(),
            painted: false,
            mask: std::mem::take(&mut masks[c]),
            cells,
            edges,
        });
    }
    let variants: Vec<Option<Vec<u8>>> = decoded.paint.iter().map(|p| p.variants.clone()).collect();
    for (k, painted) in customs.iter().enumerate() {
        let ground = painted.asset.terrain.as_ref().expect("ground texture");
        let runtime = ground
            .runtime
            .as_ref()
            .ok_or_else(|| format!("{} has no packed runtime tiles", painted.asset.id))?;
        let id = painted.asset.id.as_str();
        let atlas = &ground.atlas;
        let kind = match &ground.projection {
            Some(Projection::Cliff {
                vertical_world_size,
                start_slope,
                full_slope,
            }) => LayerKind::Cliff {
                start_slope: *start_slope as f32,
                full_slope: *full_slope as f32,
                vertical_size: *vertical_world_size as f32,
            },
            None => {
                let mut corners = [0u8; 16];
                for (mask, tile) in atlas.corners.iter().flatten().enumerate().take(16) {
                    corners[mask] = tile.unwrap_or(0) as u8;
                }
                LayerKind::Atlas {
                    columns: atlas.columns,
                    rows: atlas.rows,
                    corners,
                }
            }
        };
        let cells_data = if painted.cliff {
            Vec::new()
        } else {
            let paint_index = (0..decoded.paint.len())
                .find(|&p| custom_slot[p] == k)
                .expect("paint of a custom layer");
            let full = &atlas.full_tiles;
            codes[k]
                .iter()
                .enumerate()
                .map(|(cell, &code)| {
                    let variant = variants[paint_index]
                        .as_ref()
                        .map_or(0, |v| usize::from(v[cell]));
                    let tile = if full.is_empty() {
                        0
                    } else {
                        full[variant % full.len()]
                    };
                    [code, tile as u8]
                })
                .collect()
        };
        let reflectance = ground.reflectance as f32;
        layers.push(TerrainLayer {
            kind,
            albedo: tile_entry(id, runtime.albedo_roughness.index),
            normal: tile_entry(id, runtime.normal_opacity.index),
            occlusion: Some(tile_entry(id, runtime.occlusion_metalness.index)),
            tint: [reflectance; 3],
            painted: ground.shading == Some(Shading::Painted),
            mask: std::mem::take(&mut masks[FIXED + extras + k]),
            cells: cells_data,
            edges: None,
        });
    }

    let profile_of = |id: &str| {
        catalogue
            .get(id)
            .and_then(|a| a.water.as_ref())
            .ok_or_else(|| format!("{id} is not a catalogue water profile"))
            .and_then(water_profile)
    };
    let chosen = map
        .landscape
        .as_ref()
        .and_then(|l| l.environment.water.as_deref());
    let mut profiles =
        vec![profile_of(chosen.unwrap_or(&biome.water)).map_err(|e| format!("map water: {e}"))?];
    for id in &decoded.water_profiles {
        profiles.push(profile_of(id)?);
    }
    let mut flow: Vec<[u8; 4]> = decoded
        .water_flow
        .iter()
        .map(|f| [f.x, f.z, f.foam, f.profile])
        .collect();
    // Painted shallows take the biome's shallow water where the map names no profile, and
    // so does the ground their soft banks reach (three cells), so the sheet thins out to
    // its waterline as one water and no cell's edge shows in it.
    if let (Some(id), Some(cells)) = (&biome.shallow_water, &shallows)
        && profiles.len() < canopy_render::water::MAX_PROFILES
    {
        const BANK: usize = 3;
        let slot = profiles.len() as u8;
        profiles.push(profile_of(id).map_err(|e| format!("biome shallow water: {e}"))?);
        let side = span as usize;
        let shallow = |x: usize, z: usize| cells.kind[z * side + x] == BlockKind::Shallow;
        for (i, cell) in flow.iter_mut().enumerate().take(side * side) {
            let (x, z) = (i % side, i / side);
            let near = || {
                (z.saturating_sub(BANK)..=(z + BANK).min(side - 1)).any(|nz| {
                    (x.saturating_sub(BANK)..=(x + BANK).min(side - 1)).any(|nx| shallow(nx, nz))
                })
            };
            if cell[3] == 0 && cells.kind[i] != BlockKind::Deep && near() {
                cell[3] = slot;
            }
        }
    }
    let unreal = map
        .landscape
        .as_ref()
        .and_then(|l| l.environment.water.as_deref())
        .unwrap_or(&biome.water);
    let unreal = catalogue
        .get(unreal)
        .and_then(|a| a.water.as_ref())
        .and_then(|w| w.unreal.as_ref())
        .map(unreal_water);
    let water = WaterDesc {
        profiles,
        flow,
        decals: Vec::new(),
        unreal,
    };
    let s = &biome.surroundings;
    let abyss = abyss(data, &decoded.heights, biome);
    let terrain = TerrainDesc {
        abyss,
        caps: None,
        rocks: None,
        grass: None,
        span,
        origin,
        heights: decoded.heights,
        water: decoded.water_heights,
        layers,
        grid: TextureGrid {
            start: [layout.start[0] as f32, layout.start[1] as f32],
            cell_size: layout.cell_size as f32,
            cells: layout.cells,
        },
        surroundings: Some(Surroundings {
            floor_texture: format!("{}/albedo.png", s.floor_texture),
            floor_color: s.floor_color.linear().to_array(),
            haze_color: s.haze_color.linear().to_array(),
            haze: [s.haze_start, s.haze_end],
        }),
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
    use canopy_content::map::TextureLayout;

    const W: usize = 9;

    fn grids<'a>(heights: &'a [f32], water: &'a [f32], zero: &'a [f32]) -> Grids<'a> {
        Grids {
            vertices: W,
            heights,
            water,
            grass: zero,
            rock: zero,
            sheet: &[],
        }
    }

    #[test]
    fn later_paint_erases_earlier_paint_and_cliffs_stay_apart() {
        let heights = vec![1.0; W * W];
        let water = vec![-17.0; W * W];
        let zero = vec![0.0; W * W];
        let a = vec![1.0; W * W];
        let b: Vec<f32> = (0..W * W)
            .map(|i| if i % W >= 4 { 1.0 } else { 0.0 })
            .collect();
        let half = vec![0.5; W * W];
        let cliff = vec![1.0; W * W];
        let paints = [
            PaintWeights {
                channel: Channel::Custom(0),
                weights: &a,
            },
            PaintWeights {
                channel: Channel::Custom(1),
                weights: &b,
            },
            PaintWeights {
                channel: Channel::Fixed(DIRT),
                weights: &half,
            },
            PaintWeights {
                channel: Channel::Custom(2),
                weights: &cliff,
            },
        ];
        let masks = vertex_weights(
            &grids(&heights, &water, &zero),
            &paints,
            0,
            &[false, false, true],
            &[],
        );
        assert!(masks[SOIL].iter().all(|&v| v == 255));
        // Left: a, halved by dirt. Right: b, halved by dirt.
        assert_eq!(masks[FIXED][0], 128);
        assert_eq!(masks[FIXED + 1][0], 0);
        assert_eq!(masks[FIXED][8], 0);
        assert_eq!(masks[FIXED + 1][8], 128);
        assert_eq!(masks[DIRT][8], 128);
        // The cliff paint does not erase the grounds.
        assert_eq!(masks[FIXED + 2][8], 255);
    }

    /// Paint over a layer that fades leaves its weight whole (the later paint is laid
    /// over it); over one that does not, it takes its share.
    #[test]
    fn later_paint_keeps_a_soft_layer_whole_under_it() {
        let zero = vec![0.0; W * W];
        let heights = vec![1.0; W * W];
        let full = vec![1.0; W * W];
        let half = vec![0.5; W * W];
        let paints = [
            PaintWeights {
                channel: Channel::Fixed(FIXED),
                weights: &full,
            },
            PaintWeights {
                channel: Channel::Fixed(FIXED + 1),
                weights: &half,
            },
        ];
        let g = grids(&heights, &zero, &zero);
        let mut soft = vec![false; FIXED + 2];
        let hard = vertex_weights(&g, &paints, 2, &[], &soft);
        assert_eq!(hard[FIXED][0], 128);
        assert_eq!(hard[FIXED + 1][0], 128);
        soft[FIXED] = true;
        let kept = vertex_weights(&g, &paints, 2, &[], &soft);
        assert_eq!(kept[FIXED][0], 255);
        assert_eq!(kept[FIXED + 1][0], 128);
    }

    #[test]
    fn water_and_coverage_drive_the_built_in_layers() {
        let heights: Vec<f32> = (0..W * W).map(|i| (i % W) as f32 * 1.5).collect();
        let water = vec![2.0; W * W];
        let grass = vec![1.0; W * W];
        let zero = vec![0.0; W * W];
        let g = Grids {
            vertices: W,
            heights: &heights,
            water: &water,
            grass: &grass,
            rock: &zero,
            sheet: &[],
        };
        let masks = vertex_weights(&g, &[], 0, &[], &[]);
        // x = 0: under water (waterbed, no grass); x = 4: dry, grass.
        assert_eq!(masks[WATERBED][W * 4], 255);
        assert_eq!(masks[GRASS][W * 4], 0);
        assert_eq!(masks[GRASS][W * 4 + 4], 255);
        assert_eq!(masks[WATERBED][W * 4 + 4], 0);
        // A slope paints no rock (D125): drops are walls.
        assert_eq!(masks[ROCK][W * 4 + 4], 0);
    }

    #[test]
    fn atlas_corners_and_full_cells() {
        // Two grounds split between vertex columns 4 and 5, cells of 4 units from −0.5.
        let left: Vec<u8> = (0..W * W)
            .map(|i| if i % W < 5 { 255 } else { 0 })
            .collect();
        let right: Vec<u8> = left.iter().map(|&v| 255 - v).collect();
        let layout = TextureLayout {
            cell_size: 4.0,
            origin: [-0.5, -0.5],
            start: [-0.5, -0.5],
            cells: [2, 2],
            count: 4,
        };
        let codes = atlas_codes(&[left, right], &[false, false], W, &layout, 0.0);
        // Cell 0 spans x −0.5…3.5: all left; full.
        assert_eq!(codes[0][0], 15 | 16);
        assert_eq!(codes[1][0], 0);
        // Cell 1 spans x 3.5…7.5: west corners left, east corners right.
        assert_eq!(codes[0][1] & 15, 0b0101);
        assert_eq!(codes[1][1] & 15, 0b1010);
        // The lowest layer present takes the full tile.
        assert_eq!(codes[0][1] & 16, 16);
        assert_eq!(codes[1][1] & 16, 0);
        assert_eq!(tile_entry("asset.x", 1), "asset.x/data.bin");
        assert_eq!(tile_entry("asset.x", 3), "asset.x/data_3.bin");
    }
}
