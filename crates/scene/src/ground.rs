//! A map's ground as the renderer draws it, assembled one way for the game and the editor:
//! the world the generator makes of its blocks ([`crate::generate`]), the render terrain and
//! water over it ([`crate::terrain`]), and the surface units and scenery stand on.

use crate::{generate, surface::GroundSurface, terrain};
use canopy_content::assets::landscape::LandscapeAsset;
use canopy_content::look::BiomeConfig;
use canopy_content::map::UtcMap;
use canopy_render::{dressing::DressingDesc, terrain::TerrainDesc, water::WaterDesc};
use std::sync::Arc;

/// A map's ground: its terrain and water, the walls' meshes, and what stands on it.
pub struct MapGround {
    pub terrain: TerrainDesc,
    pub water: WaterDesc,
    /// What units and scenery stand on: the ground the generator sculpted (D122).
    pub surface: Arc<GroundSurface>,
    /// The walls' sheets; none for a map without blocks.
    pub dressing: Option<DressingDesc>,
    /// The ground per vertex before the walls sank behind them (what ground details lie
    /// on); none for a map without blocks.
    pub standing: Option<Vec<f32>>,
}

/// The ground of `map` in `biome`, `landscape` its catalogue's ground and water assets.
pub fn build(
    map: &UtcMap,
    landscape: &[LandscapeAsset],
    biome: &BiomeConfig,
) -> Result<MapGround, String> {
    let _span = tracing::info_span!("scene_ground").entered();
    // A map shaped in blocks is dressed from them (D80).
    let generated = generate::generate(map, biome)?;
    let data = generated
        .as_ref()
        .map_or(&map.authoring.terrain, |g| &g.terrain);
    let surface = Arc::new(GroundSurface::from_offsets(
        map.authoring.terrain.vertices() as usize,
        generated.as_ref().and_then(|g| g.surface.clone()),
    ));
    let standing = generated.as_ref().map(|g| g.standing.as_slice());
    let (mut terrain, water) = terrain::build(map, data, landscape, biome, standing)?;
    terrain.grass = terrain::grass(data, standing, biome);
    let Some(generated) = generated else {
        return Ok(MapGround {
            terrain,
            water,
            surface,
            dressing: None,
            standing: None,
        });
    };
    // The camera follows the ground units stand on (the levels and the shape), not the
    // ground the generator drops behind a kit's rock.
    terrain.walkable = map.authoring.terrain.heights().ok().map(|mut heights| {
        if let Some(offsets) = surface.offsets() {
            for (h, o) in heights.iter_mut().zip(offsets) {
                *h += o;
            }
        }
        heights
    });
    terrain.caps = Some(generated.caps);
    terrain.rocks = generated.rocks;
    // One light for the ground, its tops and the slabs (D193).
    terrain.lit = Some(generated.standing.clone());
    Ok(MapGround {
        terrain,
        water,
        surface,
        dressing: Some(generated.dressing),
        standing: Some(generated.standing),
    })
}
