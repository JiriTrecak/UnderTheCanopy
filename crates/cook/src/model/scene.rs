//! Reading a glb: its scene's nodes in rest pose and every triangle primitive, for the
//! model itself and for each hand-made level of detail.

use super::LodSource;
use crate::{
    anim::{self, Node},
    diag::Diagnostics,
    math::{Mat4, Vec3, normalize},
};
use serde_json::Value;

/// A glb's scene: the document, its nodes and their rest pose, the scene's nodes in walk
/// order and every primitive in rest pose.
pub(super) struct GlbScene {
    pub(super) gltf: gltf::Gltf,
    pub(super) nodes: Vec<Node>,
    /// Each node's global rest transform.
    pub(super) rest: Vec<Mat4>,
    /// The scene's nodes, parents before children.
    pub(super) order: Vec<usize>,
    pub(super) prims: Vec<Prim>,
}

impl GlbScene {
    /// Reads glb `bytes`; problems are prefixed with `what` (a level of detail), and a
    /// glb without a scene or triangles reads as none.
    pub(super) fn read(bytes: &[u8], what: Option<&str>, diags: &mut Diagnostics) -> Option<Self> {
        let say = |message: String| match what {
            Some(what) => format!("{what}: {message}"),
            None => message,
        };
        let gltf = match gltf::Gltf::from_slice(bytes) {
            Ok(gltf) => gltf,
            Err(e) => {
                diags.error(say(format!("not a readable glTF binary: {e}")));
                return None;
            }
        };
        let document = &gltf.document;
        for extension in document.extensions_required() {
            if !matches!(
                extension,
                "KHR_materials_unlit" | "KHR_materials_specular" | "KHR_texture_transform"
            ) {
                diags.error(say(format!("requires unsupported extension {extension}")));
            }
        }
        let Some(scene) = document
            .default_scene()
            .or_else(|| document.scenes().next())
        else {
            diags.error(say("has no scene".into()));
            return None;
        };
        let nodes = anim::nodes(document);
        let locals: Vec<Mat4> = nodes.iter().map(|n| n.rest_matrix).collect();
        let rest = anim::globals(&nodes, &locals);
        let mut order = Vec::new();
        for root in scene.nodes() {
            walk(root, &mut order);
        }
        let blob: &[u8] = gltf.blob.as_deref().unwrap_or_default();
        let mut prims = Vec::new();
        for &node_index in &order {
            let node = document.nodes().nth(node_index).expect("walked node");
            let Some(mesh) = node.mesh() else { continue };
            for primitive in mesh.primitives() {
                if let Some(prim) = read_primitive(&node, &primitive, blob, &rest, diags) {
                    prims.push(prim);
                }
            }
        }
        if prims.is_empty() {
            diags.error(say("has no triangles".into()));
            return None;
        }
        Some(Self {
            gltf,
            nodes,
            rest,
            order,
            prims,
        })
    }

    pub(super) fn document(&self) -> &gltf::Document {
        &self.gltf.document
    }

    /// The glb's binary chunk.
    pub(super) fn blob(&self) -> &[u8] {
        self.gltf.blob.as_deref().unwrap_or_default()
    }
}

fn walk(node: gltf::Node, order: &mut Vec<usize>) {
    order.push(node.index());
    for child in node.children() {
        walk(child, order);
    }
}

/// A glTF object's extras as JSON (`null` when it has none or they do not parse).
pub(super) fn extras(raw: &gltf::json::Extras) -> Value {
    raw.as_ref()
        .and_then(|r| serde_json::from_str(r.get()).ok())
        .unwrap_or(Value::Null)
}

pub(super) struct PrimSkin {
    /// Palette candidates: (joint node, inverse bind matrix).
    pub(super) joints: Vec<(usize, Mat4)>,
    /// Per vertex: four skin-joint indices and weights.
    pub(super) influences: Vec<([u16; 4], [f32; 4])>,
}

pub(super) struct Prim {
    pub(super) node: usize,
    pub(super) material: Option<usize>,
    /// Mesh-local positions as stored in the file.
    pub(super) local_positions: Vec<Vec3>,
    pub(super) local_normals: Vec<Vec3>,
    /// Source-space rest pose (node transforms and skins applied).
    pub(super) rest_positions: Vec<Vec3>,
    pub(super) uvs: Vec<[f64; 2]>,
    pub(super) colors: Option<Vec<[f32; 4]>>,
    pub(super) leaves: Option<Vec<[f32; 4]>>,
    /// `TEXCOORD_1`: the lightmap's coordinates.
    pub(super) lightmap_uvs: Option<Vec<[f32; 2]>>,
    /// `TANGENT`: xyz and the bitangent's sign.
    pub(super) tangents: Option<Vec<[f32; 4]>>,
    pub(super) skin: Option<PrimSkin>,
    pub(super) indices: Vec<u32>,
    /// Palette index per skin joint (or the node's own entry for rigid primitives).
    pub(super) palette_map: Vec<usize>,
}

fn read_primitive(
    node: &gltf::Node,
    primitive: &gltf::Primitive,
    blob: &[u8],
    rest: &[Mat4],
    diags: &mut Diagnostics,
) -> Option<Prim> {
    use gltf::mesh::Mode;
    let what = format!("node {:?}", node.name().unwrap_or_default());
    if primitive.mode() != Mode::Triangles {
        diags.error(format!(
            "{what}: {:?} primitives are not supported",
            primitive.mode()
        ));
        return None;
    }
    if primitive.morph_targets().len() > 0 {
        diags.warn(format!("{what}: morph targets are ignored"));
    }
    let reader = primitive.reader(|_| Some(blob));
    let Some(positions) = reader.read_positions() else {
        diags.error(format!("{what}: primitive without positions"));
        return None;
    };
    let local_positions: Vec<Vec3> = positions.map(|p| p.map(f64::from)).collect();
    let count = local_positions.len();
    let indices: Vec<u32> = match reader.read_indices() {
        Some(i) => i.into_u32().collect(),
        None => (0..count as u32).collect(),
    };
    if !indices.len().is_multiple_of(3) || indices.iter().any(|&i| i as usize >= count) {
        diags.error(format!("{what}: broken index buffer"));
        return None;
    }
    let local_normals: Vec<Vec3> = match reader.read_normals() {
        Some(n) => n.map(|n| normalize(n.map(f64::from))).collect(),
        None => {
            diags.warn(format!("{what}: no normals; computed smooth ones"));
            smooth_normals(&local_positions, &indices)
        }
    };
    let uvs: Vec<[f64; 2]> = match reader.read_tex_coords(0) {
        Some(uv) => uv.into_f32().map(|t| t.map(f64::from)).collect(),
        None => vec![[0.0; 2]; count],
    };
    let colors = reader
        .read_colors(0)
        .map(|c| c.into_rgba_f32().collect::<Vec<_>>());
    let leaves = primitive
        .get(&gltf::Semantic::Extras("LEAF".into()))
        .and_then(|accessor| gltf::accessor::Iter::<[f32; 4]>::new(accessor, |_| Some(blob)))
        .map(|it| it.collect::<Vec<_>>());
    let lightmap_uvs = reader
        .read_tex_coords(1)
        .map(|uv| uv.into_f32().collect::<Vec<_>>());
    let tangents = reader.read_tangents().map(|t| t.collect::<Vec<_>>());
    if [
        colors.as_ref().map(Vec::len),
        leaves.as_ref().map(Vec::len),
        lightmap_uvs.as_ref().map(Vec::len),
        tangents.as_ref().map(Vec::len),
    ]
    .into_iter()
    .flatten()
    .any(|n| n != count)
        || local_normals.len() != count
        || uvs.len() != count
    {
        diags.error(format!("{what}: attribute counts differ"));
        return None;
    }
    let skin = match (node.skin(), reader.read_joints(0), reader.read_weights(0)) {
        (Some(skin), Some(joints), Some(weights)) => {
            let ibms: Vec<Mat4> = match skin.reader(|_| Some(blob)).read_inverse_bind_matrices() {
                Some(m) => m.map(Mat4::from_cols_f32).collect(),
                None => vec![Mat4::IDENTITY; skin.joints().len()],
            };
            let joints_list: Vec<(usize, Mat4)> = skin
                .joints()
                .zip(ibms)
                .map(|(j, ibm)| (j.index(), ibm))
                .collect();
            let influences: Vec<([u16; 4], [f32; 4])> =
                joints.into_u16().zip(weights.into_f32()).collect();
            if influences.len() != count
                || influences
                    .iter()
                    .any(|(j, _)| j.iter().any(|&j| j as usize >= joints_list.len()))
            {
                diags.error(format!("{what}: skin joints out of range"));
                return None;
            }
            Some(PrimSkin {
                joints: joints_list,
                influences,
            })
        }
        (Some(_), _, _) => {
            diags.error(format!("{what}: skinned node without JOINTS_0/WEIGHTS_0"));
            return None;
        }
        (None, Some(_), _) => {
            diags.warn(format!("{what}: has joints but no skin; drawn rigid"));
            None
        }
        (None, None, _) => None,
    };
    let rest_positions = match &skin {
        Some(skin) => (0..count)
            .map(|v| skinned_matrix(skin, v, |n| rest[n]).transform_point(local_positions[v]))
            .collect(),
        None => local_positions
            .iter()
            .map(|&p| rest[node.index()].transform_point(p))
            .collect(),
    };
    Some(Prim {
        node: node.index(),
        material: primitive.material().index(),
        local_positions,
        local_normals,
        rest_positions,
        uvs,
        colors,
        leaves,
        lightmap_uvs,
        tangents,
        skin,
        indices,
        palette_map: Vec::new(),
    })
}

/// The weighted skinning matrix of vertex `v` with joint globals from `global`.
pub(super) fn skinned_matrix(skin: &PrimSkin, v: usize, global: impl Fn(usize) -> Mat4) -> Mat4 {
    let (joints, weights) = skin.influences[v];
    let total: f32 = weights.iter().sum();
    let mut out = [[0.0; 4]; 4];
    for k in 0..4 {
        if weights[k] <= 0.0 {
            continue;
        }
        let w = f64::from(weights[k] / if total > 0.0 { total } else { 1.0 });
        let (node, ibm) = skin.joints[joints[k] as usize];
        let m = global(node) * ibm;
        for (c, column) in out.iter_mut().enumerate() {
            for (r, value) in column.iter_mut().enumerate() {
                *value += m.0[c][r] * w;
            }
        }
    }
    if total <= 0.0 {
        return Mat4::IDENTITY;
    }
    Mat4(out)
}

fn smooth_normals(positions: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
    let mut normals = vec![[0.0; 3]; positions.len()];
    for tri in indices.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|k| positions[tri[k] as usize]);
        let (e1, e2) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        for &i in tri {
            for k in 0..3 {
                normals[i as usize][k] += n[k];
            }
        }
    }
    normals.into_iter().map(normalize).collect()
}

/// A hand-made level of detail as read: its primitives (materials already the full
/// model's), its own rest pose, and which of the full model's nodes each of its nodes is.
pub(super) struct Level {
    pub(super) name: String,
    pub(super) rest: Vec<Mat4>,
    pub(super) prims: Vec<Prim>,
    pub(super) names: Vec<String>,
    pub(super) node_map: Vec<Option<usize>>,
    pub(super) screen_size: Option<f32>,
}

/// Reads a hand-made level of detail, posed by its own nodes, its materials matched to the
/// full model's (`full`, with `full_nodes`) by name.
pub(super) fn read_level(
    lod: &LodSource,
    full: &gltf::Document,
    full_nodes: &[Node],
    diags: &mut Diagnostics,
) -> Option<Level> {
    let what = format!("level of detail {}", lod.name);
    let mut scene = GlbScene::read(&lod.glb, Some(&what), diags)?;
    // Each of the level's materials: the full model's of its name.
    let own: Vec<(Option<usize>, &str)> = scene
        .gltf
        .document
        .materials()
        .map(|m| {
            let name = m.name();
            (
                full.materials().position(|f| f.name() == name),
                name.unwrap_or_default(),
            )
        })
        .collect();
    for prim in &mut scene.prims {
        let Some(i) = prim.material else { continue };
        match own.get(i) {
            Some(&(Some(full), _)) => prim.material = Some(full),
            other => {
                diags.error(format!(
                    "{what}: material {:?} is not one of the model's",
                    other.map_or("", |&(_, name)| name)
                ));
                return None;
            }
        }
    }
    Some(Level {
        name: lod.name.clone(),
        rest: scene.rest,
        prims: scene.prims,
        node_map: scene
            .nodes
            .iter()
            .map(|n| full_nodes.iter().position(|f| f.name == n.name))
            .collect(),
        names: scene.nodes.into_iter().map(|n| n.name).collect(),
        screen_size: lod.screen_size,
    })
}
