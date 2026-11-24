//! The model's primitives merged into one stream per material, in model space: posed,
//! swayed, coloured and skinned, before quantisation.

use super::scene::{Level, Prim, skinned_matrix};
use crate::{
    diag::Diagnostics,
    math::{Mat4, Vec3, normalize},
};
use canopy_assets::{Material, Section, SkinVertex};

/// How primitives are posed into the stream.
#[derive(Clone, Copy)]
pub(super) struct Pose {
    /// Skinned vertices stay in bind space and rigid ones at their node's rest transform;
    /// a static model is posed at rest.
    pub(super) animated: bool,
    /// Source space to model space.
    pub(super) fold: Mat4,
    /// The height over which wind bends a vertex fully.
    pub(super) sway_height: f64,
    /// Whether the model sways at all.
    pub(super) sway: bool,
}

/// The merged stream with one section per material, and each hand-made level's
/// section-local index lists per section: a section holds the full mesh's vertices, then
/// each level's.
pub(super) struct Merged {
    pub(super) stream: Stream,
    pub(super) sections: Vec<Section>,
    pub(super) level_lists: Vec<Vec<Vec<u32>>>,
    pub(super) has: Optional,
}

/// The optional streams some primitive of the model or its levels carries.
#[derive(Clone, Copy)]
pub(super) struct Optional {
    pub(super) colors: bool,
    pub(super) leaves: bool,
    pub(super) lightmap_uvs: bool,
    pub(super) tangents: bool,
}

/// Merges the full model's primitives and the levels' into sections, one per drawn
/// material (`materials`, by glTF material index, in section order).
pub(super) fn merge(
    prims: &[Prim],
    levels: &[Level],
    materials: &[(Option<usize>, Material)],
    rest: &[Mat4],
    pose: &Pose,
    diags: &mut Diagnostics,
) -> Merged {
    let mut stream = Stream::default();
    let mut sections = Vec::new();
    let mut level_lists: Vec<Vec<Vec<u32>>> = vec![Vec::new(); levels.len()];
    for (slot, &(index, _)) in materials.iter().enumerate() {
        let base_vertex = stream.positions.len() as u32;
        let first_index = stream.indices.len() as u32;
        for prim in prims.iter().filter(|p| p.material == index) {
            stream.append(prim, pose, rest, base_vertex, diags);
        }
        let index_count = stream.indices.len() as u32 - first_index;
        for (level, lists) in levels.iter().zip(&mut level_lists) {
            let start = stream.indices.len();
            for prim in level.prims.iter().filter(|p| p.material == index) {
                stream.append(prim, pose, &level.rest, base_vertex, diags);
            }
            lists.push(stream.indices.drain(start..).collect());
        }
        sections.push(Section {
            material: slot as u32,
            first_index,
            index_count,
            base_vertex,
            vertex_count: stream.positions.len() as u32 - base_vertex,
        });
    }
    let all = || prims.iter().chain(levels.iter().flat_map(|l| &l.prims));
    Merged {
        stream,
        sections,
        level_lists,
        has: Optional {
            colors: all().any(|p| p.colors.is_some()),
            leaves: all().any(|p| p.leaves.is_some()),
            lightmap_uvs: all().any(|p| p.lightmap_uvs.is_some()),
            tangents: all().any(|p| p.tangents.is_some()),
        },
    }
}

/// The merged streams in model space, before quantisation.
#[derive(Default)]
pub(super) struct Stream {
    pub(super) positions: Vec<Vec3>,
    pub(super) normals: Vec<Vec3>,
    pub(super) uvs: Vec<[f64; 2]>,
    pub(super) bend: Vec<f64>,
    pub(super) colors: Vec<[u8; 4]>,
    pub(super) leaves: Vec<[u16; 4]>,
    pub(super) lightmap_uvs: Vec<[f32; 2]>,
    pub(super) tangents: Vec<[i16; 4]>,
    pub(super) skin: Vec<SkinVertex>,
    /// Section-local indices.
    pub(super) indices: Vec<u32>,
}

impl Stream {
    /// Appends `prim` posed by `rest` (its glb's node rest globals): vertices to the
    /// section starting at `base_vertex`, indices local to it.
    fn append(
        &mut self,
        prim: &Prim,
        pose: &Pose,
        rest: &[Mat4],
        base_vertex: u32,
        diags: &mut Diagnostics,
    ) {
        let Pose {
            animated,
            fold,
            sway_height,
            sway,
        } = *pose;
        let fold = &fold;
        let first = self.positions.len() as u32 - base_vertex;
        let count = prim.local_positions.len();
        // Static models are posed at rest; animated ones keep skinned vertices in bind
        // space and rigid ones at their node's rest transform.
        let shared = match (&prim.skin, animated) {
            (Some(_), false) => None,
            (Some(_), true) => Some(*fold),
            (None, _) => Some(*fold * rest[prim.node]),
        };
        let shared_normals = shared.map(|m| m.normal_matrix());
        let flip = shared.unwrap_or(*fold).determinant3() < 0.0;
        for v in 0..count {
            let (matrix, normals) = match (shared, shared_normals, &prim.skin) {
                (Some(m), Some(n), _) => (m, n),
                (_, _, Some(skin)) => {
                    let m = *fold * skinned_matrix(skin, v, |n| rest[n]);
                    (m, m.normal_matrix())
                }
                _ => unreachable!("rigid primitives share one matrix"),
            };
            self.positions
                .push(matrix.transform_point(prim.local_positions[v]));
            self.normals
                .push(normals.transform_normal(prim.local_normals[v]));
            self.uvs.push(prim.uvs[v]);
            let bend = if sway {
                (prim.local_positions[v][1] / sway_height)
                    .clamp(0.0, 1.0)
                    .powi(2)
            } else {
                0.0
            };
            self.bend.push(bend);
            let color = prim.colors.as_ref().map_or([1.0; 4], |c| c[v]);
            self.colors
                .push(color.map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
            let leaf = prim.leaves.as_ref().map_or([0.0; 4], |l| l[v]);
            self.leaves
                .push(leaf.map(|c| (c.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16));
            self.lightmap_uvs
                .push(prim.lightmap_uvs.as_ref().map_or([0.0; 2], |l| l[v]));
            // a tangent turns with the surface; a mirroring transform turns its bitangent over
            let tangent = prim.tangents.as_ref().map_or([0.0; 4], |t| {
                let d = normalize(matrix.transform_vector([
                    f64::from(t[v][0]),
                    f64::from(t[v][1]),
                    f64::from(t[v][2]),
                ]));
                let side = if (t[v][3] < 0.0) != flip { -1.0 } else { 1.0 };
                [d[0], d[1], d[2], side]
            });
            self.tangents
                .push(tangent.map(|c| (c.clamp(-1.0, 1.0) * 32767.0).round() as i16));
            if animated {
                self.skin.push(match &prim.skin {
                    Some(skin) => {
                        let (joints, weights) = skin.influences[v];
                        quantise_skin(
                            joints.map(|j| prim.palette_map[j as usize] as u8),
                            weights,
                            diags,
                        )
                    }
                    None => SkinVertex {
                        joints: [prim.palette_map[0] as u8, 0, 0, 0],
                        weights: [255, 0, 0, 0],
                    },
                });
            }
        }
        for tri in prim.indices.chunks_exact(3) {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| first + i);
            if flip {
                self.indices.extend([a, c, b]);
            } else {
                self.indices.extend([a, b, c]);
            }
        }
    }
}

/// Unorm8 weights that sum to exactly 255 (largest remainders get the rest).
fn quantise_skin(joints: [u8; 4], weights: [f32; 4], diags: &mut Diagnostics) -> SkinVertex {
    let weights = weights.map(|w| w.max(0.0));
    let total: f32 = weights.iter().sum();
    if (total - 1.0).abs() > 0.02 {
        diags.warn("skin weights do not sum to 1 (renormalised)");
    }
    if total <= 0.0 {
        diags.warn("vertex without skin weight (bound to its first joint)");
        return SkinVertex {
            joints,
            weights: [255, 0, 0, 0],
        };
    }
    let scaled = weights.map(|w| f64::from(w / total) * 255.0);
    let mut q = scaled.map(|s| s.floor() as u8);
    let mut rest = 255 - q.iter().map(|&v| u32::from(v)).sum::<u32>();
    let mut order = [0usize, 1, 2, 3];
    order.sort_by(|&a, &b| {
        let (fa, fb) = (scaled[a] - scaled[a].floor(), scaled[b] - scaled[b].floor());
        fb.total_cmp(&fa).then(a.cmp(&b))
    });
    for &k in order.iter().cycle() {
        if rest == 0 {
            break;
        }
        q[k] += 1;
        rest -= 1;
    }
    // Unused slots point at joint 0 with no weight.
    let joints = std::array::from_fn(|k| if q[k] == 0 { 0 } else { joints[k] });
    SkinVertex { joints, weights: q }
}

/// Octahedral encoding as snorm16 ×2.
pub(super) fn octahedral(n: Vec3) -> [i16; 2] {
    let n = normalize(n);
    let l1 = n[0].abs() + n[1].abs() + n[2].abs();
    let (mut x, mut y) = (n[0] / l1, n[1] / l1);
    if n[2] < 0.0 {
        let sign = |v: f64| if v >= 0.0 { 1.0 } else { -1.0 };
        (x, y) = ((1.0 - y.abs()) * sign(x), (1.0 - x.abs()) * sign(y));
    }
    [x, y].map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16)
}

/// Inverse of [`octahedral`], for tests and inspection.
#[cfg(test)]
fn octahedral_decode(e: [i16; 2]) -> Vec3 {
    let (x, y) = (f64::from(e[0]) / 32767.0, f64::from(e[1]) / 32767.0);
    let z = 1.0 - x.abs() - y.abs();
    let t = (-z).max(0.0);
    let sign = |v: f64| if v >= 0.0 { 1.0 } else { -1.0 };
    normalize([x - t * sign(x), y - t * sign(y), z])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn octahedral_normals_round_trip() {
        for n in [
            [0.0, 1.0, 0.0],
            [0.0, 0.0, -1.0],
            [0.3, -0.5, 0.8],
            [-0.7, 0.1, -0.7],
        ] {
            let n = normalize(n);
            let back = octahedral_decode(octahedral(n));
            let dot: f64 = (0..3).map(|k| n[k] * back[k]).sum();
            assert!(dot > 0.99999, "{n:?} → {back:?}");
        }
    }

    #[test]
    fn skin_weights_sum_to_255() {
        let mut diags = Diagnostics::new("test");
        for weights in [
            [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 0.0],
            [0.5, 0.25, 0.125, 0.125],
            [0.7, 0.2, 0.1, 0.0],
        ] {
            let q = quantise_skin([1, 2, 3, 4], weights, &mut diags);
            assert_eq!(q.weights.iter().map(|&w| u32::from(w)).sum::<u32>(), 255);
        }
        assert!(diags.list.is_empty());
    }
}
