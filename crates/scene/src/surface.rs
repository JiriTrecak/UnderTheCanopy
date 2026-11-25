//! The ground as players see it (D122): the simulation's level heights plus the map's
//! sculpted shape, which the simulation never walks on. Units, buildings, trees, placed
//! scenery, ragdolls, missiles and flyers stand on it; the terrain draws it. [`Floors`]
//! is what the presenter and the effects it places stand things on: a bridge deck where
//! they walk one, else this ground.

use canopy_content::map::{MAP_HALO, UtcMap, blocks::Blocks};
use canopy_sim::{entity::Milli, terrain::Terrain};
use glam::Vec3;
use std::sync::Arc;

/// A simulation position in cells (world units).
pub(crate) fn cells(p: Milli) -> (f64, f64) {
    (
        f64::from(p.x) / f64::from(Milli::CELL),
        f64::from(p.y) / f64::from(Milli::CELL),
    )
}

/// What things stand on: a deck where they walk one, else the simulation's ground with
/// the map's sculpted lift.
#[derive(Debug, Clone)]
pub struct Floors {
    terrain: Arc<Terrain>,
    surface: Arc<GroundSurface>,
}

impl Floors {
    pub fn new(terrain: Arc<Terrain>, surface: Arc<GroundSurface>) -> Self {
        Self { terrain, surface }
    }

    pub fn terrain(&self) -> &Terrain {
        &self.terrain
    }

    pub fn surface(&self) -> &GroundSurface {
        &self.surface
    }

    /// The height of the floor at `position`: deck `deck`, else the ground as drawn.
    pub fn floor(&self, position: Milli, deck: Option<&str>) -> f32 {
        let (x, y) = cells(position);
        let lift = if deck.is_none() {
            self.surface.lift(x, y)
        } else {
            0.0
        };
        (self
            .terrain
            .floor(x, y, deck)
            .unwrap_or_else(|| self.terrain.field().sample(x, y))
            + lift) as f32
    }

    /// The point on the ground as drawn under `position`, world units.
    pub fn ground(&self, position: Milli) -> Vec3 {
        let (x, z) = cells(position);
        Vec3::new(x as f32, self.floor(position, None), z as f32)
    }
}

/// The sculpted offsets over the simulation's ground, per terrain vertex.
#[derive(Debug, Clone, Default)]
pub struct GroundSurface {
    /// Vertices per side.
    vertices: usize,
    /// Metres per vertex (row index z, from the halo's corner); `None` on a map without a
    /// shape, where the surface is the simulation's ground.
    offsets: Option<Vec<f32>>,
}

impl GroundSurface {
    /// The surface of `map`'s blocks (none without a shape).
    pub fn of(map: &UtcMap) -> Self {
        let offsets = Blocks::of(&map.authoring.terrain)
            .and_then(Result::ok)
            .and_then(|b| b.surface_offsets());
        Self::from_offsets(map.authoring.terrain.vertices() as usize, offsets)
    }

    /// The surface of centimetre offsets per vertex ([`Blocks::surface_offsets`]).
    pub fn from_offsets(vertices: usize, offsets: Option<Vec<i16>>) -> Self {
        Self {
            vertices,
            offsets: offsets
                .filter(|o| o.len() == vertices * vertices)
                .map(|o| o.into_iter().map(|cm| f32::from(cm) / 100.0).collect()),
        }
    }

    /// Whether the map has a shape at all.
    pub fn shaped(&self) -> bool {
        self.offsets.is_some()
    }

    /// The offset of every vertex in metres, when the map has a shape.
    pub fn offsets(&self) -> Option<&[f32]> {
        self.offsets.as_deref()
    }

    /// How far the surface lies over the simulation's ground at world (`x`, `z`), bilinear
    /// between vertices as the terrain draws it.
    pub fn lift(&self, x: f64, z: f64) -> f64 {
        let Some(offsets) = &self.offsets else {
            return 0.0;
        };
        let last = (self.vertices - 1) as f64;
        let fx = (x + f64::from(MAP_HALO)).clamp(0.0, last);
        let fz = (z + f64::from(MAP_HALO)).clamp(0.0, last);
        let (x0, z0) = (fx.floor() as usize, fz.floor() as usize);
        let (x1, z1) = (
            (x0 + 1).min(self.vertices - 1),
            (z0 + 1).min(self.vertices - 1),
        );
        let (tx, tz) = (fx - x0 as f64, fz - z0 as f64);
        let at = |x: usize, z: usize| f64::from(offsets[z * self.vertices + x]);
        (at(x0, z0) * (1.0 - tx) + at(x1, z0) * tx) * (1.0 - tz)
            + (at(x0, z1) * (1.0 - tx) + at(x1, z1) * tx) * tz
    }

    /// The highest the surface lies over the simulation's ground within the rectangle
    /// centred on (`x`, `z`) with half extents `half` (x, z): where a building on sculpted
    /// ground stands, its foundation filling down to the rest (D122). The surface is
    /// bilinear between vertices, so its highest point is a vertex inside or a corner.
    pub fn highest(&self, x: f64, z: f64, half: [f64; 2]) -> f64 {
        if self.offsets.is_none() {
            return 0.0;
        }
        let (x0, x1) = (x - half[0], x + half[0]);
        let (z0, z1) = (z - half[1], z + half[1]);
        let mut best = [(x0, z0), (x1, z0), (x0, z1), (x1, z1)]
            .into_iter()
            .map(|(x, z)| self.lift(x, z))
            .fold(f64::MIN, f64::max);
        let mut vz = z0.ceil();
        while vz <= z1 {
            let mut vx = x0.ceil();
            while vx <= x1 {
                best = best.max(self.lift(vx, vz));
                vx += 1.0;
            }
            vz += 1.0;
        }
        best
    }

    /// `ground` (one height per vertex) raised onto the surface.
    pub fn raise(&self, ground: &mut [f32]) {
        if let Some(offsets) = &self.offsets
            && offsets.len() == ground.len()
        {
            for (h, o) in ground.iter_mut().zip(offsets) {
                *h += o;
            }
        }
    }
}
