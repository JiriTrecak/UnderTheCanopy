//! A map's ground details laid on its ground (D133): every authored detail
//! (`details.json`) as triangles that follow the ground under it, for
//! [`canopy_render::details`]. A detail on level ground is one quad; on sculpted ground
//! and slopes it is cut along the ground's own triangles, and it leaves out walls. The
//! details of a set are drawn layer by layer (its groups in the set's order: a stain
//! under a crack under a stone), and within a layer in the order they were placed; the
//! list is cut into runs by layer and place, so the renderer draws what is in view.
//! Nothing here is simulation: the game never reads a detail.

use canopy_content::map::{Detail, MAP_HALO, UtcMap};
use canopy_render::details::{DetailBatch, DetailRecord, DetailRun, DetailVertex, DetailsDesc};
use canopy_render::environment::{DetailPiece, DetailSet};
use glam::{Vec2, Vec3};

/// How far over the ground a detail lies, metres (with the pipeline's depth bias, clear
/// of the ground at every distance).
const LIFT: f32 = 0.02;
/// Details whose centres share a square of this side form a run, metres.
const PLACE: f32 = 32.0;
/// Ground steeper than this is a wall (its normal's y): no detail lies on it.
const STEEP: f32 = 0.6;
/// Ground that differs by less than this under a whole detail is level, metres.
const LEVEL: f32 = 0.002;

/// The ground details lie on: its height per vertex, `side` a row, from world
/// −[`MAP_HALO`] in steps of a metre.
#[derive(Debug, Clone, Copy)]
pub struct Ground<'a> {
    pub heights: &'a [f32],
    pub side: usize,
}

impl Ground<'_> {
    fn vertex(&self, x: usize, z: usize) -> f32 {
        self.heights[z.min(self.side - 1) * self.side + x.min(self.side - 1)]
    }

    /// The height at grid point (`x`, `z`), bilinear.
    fn at(&self, x: f32, z: f32) -> f32 {
        let (x, z) = (x.max(0.0), z.max(0.0));
        let (ix, iz) = (x.floor() as usize, z.floor() as usize);
        let (fx, fz) = (x - x.floor(), z - z.floor());
        let a = self.vertex(ix, iz);
        let b = self.vertex(ix + 1, iz);
        let c = self.vertex(ix, iz + 1);
        let d = self.vertex(ix + 1, iz + 1);
        a + (b - a) * fx + (c - a) * fz + (a - b - c + d) * fx * fz
    }

    /// The ground's smooth normal at grid point `p`, as the terrain shades it.
    fn normal(&self, p: Vec2) -> Vec3 {
        Vec3::new(
            self.at(p.x - 1.0, p.y) - self.at(p.x + 1.0, p.y),
            2.0,
            self.at(p.x, p.y - 1.0) - self.at(p.x, p.y + 1.0),
        )
        .normalize()
    }
}

/// The heights of `map` per vertex (`terrain/heights.grid`), for [`Ground`]; none when
/// they do not fit the map.
pub fn heights(map: &UtcMap) -> Option<Vec<f32>> {
    let terrain = &map.authoring.terrain;
    let side = terrain.vertices() as usize;
    (terrain.heights.0.len() == side * side * 4).then(|| {
        terrain
            .heights
            .0
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    })
}

/// The details of `map` laid on its ground: `standing` where a generator sculpted it
/// (its ground per vertex), the map's own heights otherwise.
pub fn of_map(map: &UtcMap, standing: Option<&[f32]>, sets: &[DetailSet]) -> Option<DetailsDesc> {
    // The bases' decals under their hall spots (D167), before the authored details.
    let decals: Vec<Detail> = map.bases.iter().filter_map(|b| b.decal_detail()).collect();
    let joined: Vec<Detail>;
    let details: &[Detail] = if decals.is_empty() {
        &map.authoring.details
    } else {
        joined = decals
            .into_iter()
            .chain(map.authoring.details.iter().cloned())
            .collect();
        &joined
    };
    if details.is_empty() || sets.is_empty() {
        return None;
    }
    let side = map.authoring.terrain.vertices() as usize;
    let own;
    let heights = match standing {
        Some(standing) => standing,
        None => {
            own = heights(map)?;
            &own
        }
    };
    if heights.len() != side * side {
        tracing::warn!(
            heights = heights.len(),
            side,
            "ground details: the ground does not fit the map, none shown"
        );
        return None;
    }
    build(details, sets, Ground { heights, side })
}

/// One detail to lay: where in the drawing order it comes and what it shows.
struct Laid<'a> {
    set: usize,
    layer: usize,
    place: (i32, i32),
    detail: &'a Detail,
    piece: &'a DetailPiece,
}

/// The details of `map`'s list laid on `ground` in the biome's `sets`. Details of a set
/// or a piece the biome does not have are left out (one warning). None when nothing is
/// laid.
pub fn build(details: &[Detail], sets: &[DetailSet], ground: Ground<'_>) -> Option<DetailsDesc> {
    if details.is_empty() || sets.is_empty() || ground.side < 2 {
        return None;
    }
    let _span = tracing::info_span!("details_build", count = details.len()).entered();
    let layers: Vec<Vec<&str>> = sets.iter().map(DetailSet::groups).collect();
    let mut unknown = 0usize;
    let mut laid: Vec<Laid> = details
        .iter()
        .filter_map(|detail| {
            let found = sets
                .iter()
                .position(|s| s.id == detail.set)
                .and_then(|set| {
                    let (_, piece) = sets[set].piece(&detail.piece)?;
                    let layer = layers[set].iter().position(|g| *g == piece.group)?;
                    Some(Laid {
                        set,
                        layer,
                        place: (
                            (detail.x as f32 / PLACE).floor() as i32,
                            (detail.z as f32 / PLACE).floor() as i32,
                        ),
                        detail,
                        piece,
                    })
                });
            if found.is_none() {
                unknown += 1;
            }
            found
        })
        .collect();
    if unknown > 0 {
        tracing::warn!(
            count = unknown,
            "ground details of sets or pieces the biome does not have: not shown"
        );
    }
    // Stable: details of one layer and place keep the order they were placed in.
    laid.sort_by_key(|l| (l.set, l.layer, l.place.1, l.place.0));
    let mut batches: Vec<DetailBatch> = sets
        .iter()
        .map(|set| DetailBatch {
            albedo: set.albedo.clone(),
            relief: set.relief.clone(),
            ..Default::default()
        })
        .collect();
    let mut run: Option<(usize, usize, (i32, i32))> = None;
    for l in &laid {
        let batch = &mut batches[l.set];
        let first = batch.indices.len() as u32;
        let Some((lo, hi)) = lay(batch, ground, l.detail, l.piece, sets[l.set].cells) else {
            continue;
        };
        let indices = first..batch.indices.len() as u32;
        let key = (l.set, l.layer, l.place);
        match batch.runs.last_mut() {
            Some(last) if run == Some(key) => {
                last.lo = last.lo.min(lo);
                last.hi = last.hi.max(hi);
                last.indices.end = indices.end;
            }
            _ => batch.runs.push(DetailRun { lo, hi, indices }),
        }
        run = Some(key);
    }
    let desc = DetailsDesc { batches };
    tracing::info!(
        details = desc.batches.iter().map(|b| b.records.len()).sum::<usize>(),
        triangles = desc
            .batches
            .iter()
            .map(|b| b.indices.len() / 3)
            .sum::<usize>(),
        "ground details"
    );
    (!desc.is_empty()).then_some(desc)
}

/// Lays one detail into `batch`; its bounds, or none when no ground carries it.
fn lay(
    batch: &mut DetailBatch,
    ground: Ground<'_>,
    detail: &Detail,
    piece: &DetailPiece,
    cells: u32,
) -> Option<(Vec3, Vec3)> {
    let halo = MAP_HALO as f32;
    let cells = cells.max(1) as f32;
    let [span_x, span_z] = piece.span.map(|s| s.max(1) as f32);
    let width = detail.size as f32;
    let extent = Vec2::new(width, width * span_z / span_x);
    let (sin, cos) = (detail.yaw as f32).sin_cos();
    // The image's right and down on the ground, and the detail's centre, in grid space.
    let (right, down) = (Vec2::new(cos, sin), Vec2::new(-sin, cos));
    let centre = Vec2::new(detail.x as f32 + halo, detail.z as f32 + halo);
    let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)]
        .map(|(u, v): (f32, f32)| centre + right * (u * extent.x) + down * (v * extent.y));
    let lo = corners.iter().fold(Vec2::MAX, |a, c| a.min(*c));
    let hi = corners.iter().fold(Vec2::MIN, |a, c| a.max(*c));
    let last = (ground.side - 1) as f32;
    if hi.x <= 0.0 || hi.y <= 0.0 || lo.x >= last || lo.y >= last {
        return None;
    }
    let (x0, z0) = (
        lo.x.floor().max(0.0) as usize,
        lo.y.floor().max(0.0) as usize,
    );
    let (x1, z1) = (
        (hi.x.ceil() as usize).min(ground.side - 1),
        (hi.y.ceil() as usize).min(ground.side - 1),
    );
    let record = batch.records.len() as u32;
    let first = batch.vertices.len();
    let local = |p: Vec2| {
        let d = p - centre;
        [d.dot(right) / extent.x + 0.5, d.dot(down) / extent.y + 0.5]
    };
    let mut vertex = |p: Vec2, y: f32, normal: Vec3| -> u32 {
        batch.vertices.push(DetailVertex {
            position: [p.x - halo, y + LIFT, p.y - halo],
            local: local(p),
            slope: [normal.x, normal.z],
            record,
        });
        (batch.vertices.len() - 1) as u32
    };
    // Level ground under all of it: one quad.
    let base = ground.vertex(x0, z0);
    let level = (z0..=z1).all(|z| (x0..=x1).all(|x| (ground.vertex(x, z) - base).abs() < LEVEL));
    if level {
        let at = corners.map(|c| vertex(c, base, Vec3::Y));
        batch
            .indices
            .extend_from_slice(&[at[0], at[1], at[2], at[0], at[2], at[3]]);
    } else {
        // Cut along the ground's triangles (each cell split from (x+1, z) to (x, z+1)).
        let mut cut = Vec::with_capacity(8);
        let mut spare = Vec::with_capacity(8);
        for z in z0..z1 {
            for x in x0..x1 {
                let (fx, fz) = (x as f32, z as f32);
                let a = Vec3::new(fx, ground.vertex(x, z), fz);
                let b = Vec3::new(fx + 1.0, ground.vertex(x + 1, z), fz);
                let c = Vec3::new(fx, ground.vertex(x, z + 1), fz + 1.0);
                let d = Vec3::new(fx + 1.0, ground.vertex(x + 1, z + 1), fz + 1.0);
                for triangle in [[a, c, b], [b, c, d]] {
                    let face = (triangle[1] - triangle[0])
                        .cross(triangle[2] - triangle[0])
                        .normalize();
                    if face.y < STEEP {
                        continue;
                    }
                    cut.clear();
                    cut.extend_from_slice(&corners);
                    let flat = triangle.map(|p| Vec2::new(p.x, p.z));
                    for e in 0..3 {
                        clip(
                            &mut cut,
                            &mut spare,
                            flat[e],
                            flat[(e + 1) % 3],
                            flat[(e + 2) % 3],
                        );
                    }
                    if cut.len() < 3 {
                        continue;
                    }
                    let fan: Vec<u32> = cut
                        .iter()
                        .map(|&p| {
                            // On the triangle's plane; shaded with the ground's smooth
                            // normal unless a wall beside it tilts that.
                            let y = triangle[0].y
                                - (face.x * (p.x - triangle[0].x) + face.z * (p.y - triangle[0].z))
                                    / face.y;
                            let smooth = ground.normal(p);
                            vertex(p, y, if smooth.y < STEEP { face } else { smooth })
                        })
                        .collect();
                    for k in 1..fan.len() - 1 {
                        batch
                            .indices
                            .extend_from_slice(&[fan[0], fan[k], fan[k + 1]]);
                    }
                }
            }
        }
    }
    if batch.vertices.len() == first {
        return None;
    }
    batch.records.push(DetailRecord {
        rect: [
            piece.cell[0] as f32 / cells,
            piece.cell[1] as f32 / cells,
            span_x / cells,
            span_z / cells,
        ],
        tangent: [cos, sin],
        extent: extent.to_array(),
        relief: piece.relief * width,
        pad: [0.0; 3],
    });
    let bounds = batch.vertices[first..].iter().fold(
        (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
        |(lo, hi), v| {
            let p = Vec3::from(v.position);
            (lo.min(p), hi.max(p))
        },
    );
    Some(bounds)
}

/// Keeps the part of the convex polygon `points` on the side of the line `a`–`b` where
/// `inside` lies (Sutherland–Hodgman; `spare` is scratch).
fn clip(points: &mut Vec<Vec2>, spare: &mut Vec<Vec2>, a: Vec2, b: Vec2, inside: Vec2) {
    let edge = b - a;
    let sign = edge.perp_dot(inside - a).signum();
    let side = |p: Vec2| edge.perp_dot(p - a) * sign;
    spare.clear();
    for i in 0..points.len() {
        let (p, q) = (points[i], points[(i + 1) % points.len()]);
        let (sp, sq) = (side(p), side(q));
        if sp >= 0.0 {
            spare.push(p);
        }
        if (sp > 0.0 && sq < 0.0) || (sp < 0.0 && sq > 0.0) {
            spare.push(p + (q - p) * (sp / (sp - sq)));
        }
    }
    std::mem::swap(points, spare);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> DetailSet {
        let piece = |name: &str, group: &str, cell: [u32; 2]| DetailPiece {
            name: name.into(),
            group: group.into(),
            cell,
            span: [1, 1],
            size: [0.5, 1.5],
            relief: 0.05,
        };
        DetailSet {
            id: "test".into(),
            name: "Test".into(),
            albedo: "test/albedo.png".into(),
            relief: None,
            cells: 4,
            bases: false,
            pieces: vec![
                piece("stain", "stains", [0, 0]),
                piece("slab", "stones", [1, 0]),
                piece("wide", "stones", [2, 0]),
            ],
        }
    }

    fn detail(piece: &str, x: f64, z: f64, yaw: f64, size: f64) -> Detail {
        Detail {
            set: "test".into(),
            piece: piece.into(),
            x,
            z,
            yaw,
            size,
            patch: None,
        }
    }

    /// The area of a batch's triangles seen from above, and in its image.
    fn areas(batch: &DetailBatch) -> (f32, f32) {
        batch.indices.chunks_exact(3).fold((0.0, 0.0), |(w, l), t| {
            let v = |i: usize| batch.vertices[t[i] as usize];
            let p = |i: usize| Vec2::new(v(i).position[0], v(i).position[2]);
            let u = |i: usize| Vec2::from(v(i).local);
            (
                w + (p(1) - p(0)).perp_dot(p(2) - p(0)).abs() * 0.5,
                l + (u(1) - u(0)).perp_dot(u(2) - u(0)).abs() * 0.5,
            )
        })
    }

    #[test]
    fn a_detail_on_level_ground_is_one_quad() {
        let side = 2 * MAP_HALO as usize + 9;
        let heights = vec![3.0; side * side];
        let ground = Ground {
            heights: &heights,
            side,
        };
        let desc = build(&[detail("slab", 4.3, 4.6, 0.7, 1.2)], &[set()], ground).unwrap();
        let batch = &desc.batches[0];
        assert_eq!((batch.vertices.len(), batch.indices.len()), (4, 6));
        assert!(batch.vertices.iter().all(|v| v.position[1] == 3.0 + LIFT));
        let (world, image) = areas(batch);
        assert!((world - 1.2 * 1.2).abs() < 1e-4 && (image - 1.0).abs() < 1e-4);
        assert_eq!(batch.records[0].rect, [0.25, 0.0, 0.25, 0.25]);
        assert!((batch.records[0].relief - 0.06).abs() < 1e-6);
    }

    #[test]
    fn a_detail_on_a_slope_follows_it_whole() {
        // Ground rising 0.3 m a metre along x, with a bump.
        let side = 2 * MAP_HALO as usize + 9;
        let mut heights: Vec<f32> = (0..side * side).map(|i| (i % side) as f32 * 0.3).collect();
        heights[(MAP_HALO as usize + 4) * side + MAP_HALO as usize + 4] += 0.2;
        let ground = Ground {
            heights: &heights,
            side,
        };
        let desc = build(&[detail("slab", 4.3, 4.6, 0.7, 1.4)], &[set()], ground).unwrap();
        let batch = &desc.batches[0];
        // Cut along the ground's triangles, it still covers all of itself once.
        let (world, image) = areas(batch);
        assert!((world - 1.4 * 1.4).abs() < 1e-3, "{world}");
        assert!((image - 1.0).abs() < 1e-3, "{image}");
        // Every vertex lies on the ground's own triangles.
        let halo = MAP_HALO as f32;
        for v in &batch.vertices {
            let (x, z) = (v.position[0] + halo, v.position[2] + halo);
            let (ix, iz) = (x.floor(), z.floor());
            let (fx, fz) = (x - ix, z - iz);
            let h = |dx: usize, dz: usize| ground.vertex(ix as usize + dx, iz as usize + dz);
            let y = if fx + fz <= 1.0 {
                h(0, 0) + (h(1, 0) - h(0, 0)) * fx + (h(0, 1) - h(0, 0)) * fz
            } else {
                h(1, 1) + (h(0, 1) - h(1, 1)) * (1.0 - fx) + (h(1, 0) - h(1, 1)) * (1.0 - fz)
            };
            assert!((v.position[1] - LIFT - y).abs() < 2e-3, "{v:?} over {y}");
            assert!(v.slope[0] < -0.1, "leans back down the slope: {v:?}");
        }
    }

    #[test]
    fn walls_carry_no_detail() {
        // A 3 m wall along x = 4: the detail lies on both levels and skips the wall's cell.
        let side = 2 * MAP_HALO as usize + 9;
        let heights: Vec<f32> = (0..side * side)
            .map(|i| {
                if i % side > MAP_HALO as usize + 4 {
                    3.0
                } else {
                    0.0
                }
            })
            .collect();
        let ground = Ground {
            heights: &heights,
            side,
        };
        let desc = build(&[detail("slab", 4.5, 4.5, 0.0, 3.0)], &[set()], ground).unwrap();
        let batch = &desc.batches[0];
        let (world, _) = areas(batch);
        assert!((world - 3.0 * 2.0).abs() < 1e-3, "{world}");
        assert!(batch.vertices.iter().all(|v| {
            let y = v.position[1] - LIFT;
            y.abs() < 1e-4 || (y - 3.0).abs() < 1e-4
        }));
    }

    #[test]
    fn layers_draw_in_the_sets_order_and_runs_cover_the_list() {
        let side = 2 * MAP_HALO as usize + 129;
        let heights = vec![0.0; side * side];
        let ground = Ground {
            heights: &heights,
            side,
        };
        // Placed stone first, far apart, with a piece nobody has in between.
        let details = [
            detail("slab", 2.0, 2.0, 0.0, 1.0),
            detail("stain", 2.5, 2.0, 0.0, 1.0),
            detail("gone", 3.0, 2.0, 0.0, 1.0),
            detail("wide", 100.0, 100.0, 0.0, 1.0),
            detail("stain", 100.5, 100.0, 1.0, 1.0),
            detail("slab", 2.2, 2.0, 0.0, 1.0),
        ];
        let desc = build(&details, &[set()], ground).unwrap();
        let batch = &desc.batches[0];
        // Stains under stones; within the stones' layer and place, the placing order.
        let cell_of = |record: &DetailRecord| (record.rect[0] * 4.0).round() as u32;
        let order: Vec<u32> = batch.records.iter().map(cell_of).collect();
        assert_eq!(order, [0, 0, 1, 1, 2]);
        assert!(batch.records[2].extent[0] == 1.0 && batch.vertices[8].position[0] < 2.0);
        assert_eq!(batch.runs.len(), 4, "two layers in two places");
        let mut next = 0;
        for run in &batch.runs {
            assert_eq!(run.indices.start, next);
            next = run.indices.end;
            for &i in &batch.indices[run.indices.start as usize..run.indices.end as usize] {
                let p = Vec3::from(batch.vertices[i as usize].position);
                assert!(p.cmpge(run.lo).all() && p.cmple(run.hi).all());
            }
        }
        assert_eq!(next as usize, batch.indices.len());
        // The same list lays the same mesh.
        assert_eq!(build(&details, &[set()], ground).unwrap(), desc);
    }
}
