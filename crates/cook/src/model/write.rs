//! The cooked model blob: streams quantised, levels of detail and the shadow stream
//! appended, clips and sockets, and the metadata that points into it all.

use super::{
    Frame, ModelSource,
    bounds::aabb,
    levels::{authored_levels, depth_stream, simplify_levels},
    prototype,
    scene::Level,
    skeleton::{Palette, Rig, ancestor_in},
    streams::{Merged, octahedral},
};
use crate::{anim::Node, math::Vec3};
use canopy_assets::{
    AnimationState, BlobBuilder, Clip, DepthStream, EntryKind, IndexFormat, Lod, Material,
    ModelMeta, Skeleton, SkinVertex, Socket, Vertex, Wind,
};

/// Everything a model's blob is written from.
pub(super) struct Model<'a> {
    pub(super) source: &'a ModelSource<'a>,
    pub(super) nodes: &'a [Node],
    pub(super) palette: &'a Palette,
    pub(super) merged: Merged,
    pub(super) levels: &'a [Level],
    /// In section order.
    pub(super) materials: Vec<Material>,
    pub(super) rig: Rig<'a>,
    pub(super) animated: bool,
    pub(super) ragdoll: Option<canopy_assets::Ragdoll>,
    pub(super) rest_bounds: (Vec3, Vec3),
    pub(super) culling: (Vec3, Vec3),
    pub(super) states: Vec<AnimationState>,
    pub(super) wind: Option<Wind>,
    pub(super) plant_height: Option<f32>,
    pub(super) frame: &'a Frame,
}

pub(super) fn write(model: Model) -> Vec<u8> {
    let Model {
        source,
        nodes,
        palette,
        mut merged,
        levels,
        materials,
        rig,
        animated,
        ragdoll,
        rest_bounds,
        culling,
        states,
        wind,
        plant_height,
        frame,
    } = model;
    let has = merged.has;
    let stream = &mut merged.stream;
    let quant = Quantiser::new(rest_bounds, &stream.uvs);
    let mut builder = BlobBuilder::new();
    let vertices: Vec<Vertex> = (0..stream.positions.len())
        .map(|i| Vertex {
            position: quant.position(stream.positions[i], stream.bend[i]),
            normal: octahedral(stream.normals[i]),
            uv: quant.uv(stream.uvs[i]),
        })
        .collect();
    let skin: Option<Vec<SkinVertex>> = animated.then(|| stream.skin.clone());
    let vertices_span = builder.push(&vertices);
    let colors_span = has.colors.then(|| builder.push(&stream.colors));
    let leaves_span = has.leaves.then(|| builder.push(&stream.leaves));
    let lightmap_uvs_span = has.lightmap_uvs.then(|| builder.push(&stream.lightmap_uvs));
    let tangents_span = has.tangents.then(|| builder.push(&stream.tangents));
    let skin_span = skin.as_ref().map(|s| builder.push(s));
    let max_section_vertices = merged
        .sections
        .iter()
        .map(|s| s.vertex_count)
        .max()
        .unwrap_or(0);
    let index_format = if max_section_vertices <= 65536 {
        IndexFormat::U16
    } else {
        IndexFormat::U32
    };
    // Levels of detail: the hand-made ones, or coarser index lists over the full mesh's
    // vertices; either way their indices follow the full ones.
    let generated = if levels.is_empty() {
        simplify_levels(stream, &merged.sections, rest_bounds)
            .into_iter()
            .map(|(error, lists)| (error, None, lists))
            .collect()
    } else {
        authored_levels(stream, &merged.sections, levels, merged.level_lists)
    };
    let mut lods = Vec::new();
    for (error, screen_size, lists) in generated {
        let ranges = lists
            .iter()
            .map(|list| {
                let first = stream.indices.len() as u32;
                stream.indices.extend_from_slice(list);
                [first, list.len() as u32]
            })
            .collect();
        lods.push(Lod {
            error,
            screen_size,
            sections: ranges,
            depth: [0, 0],
        });
    }
    let indices_span = push_indices(&mut builder, index_format, &stream.indices);

    let depth = depth_stream(
        &vertices,
        skin.as_deref(),
        &stream.indices,
        &merged.sections,
        &materials,
        &mut lods,
    );
    let depth_positions = builder.push(&depth.positions);
    let depth_skin = depth.skin.as_ref().map(|s| builder.push(s));
    let depth_format = if depth.positions.len() <= 65536 {
        IndexFormat::U16
    } else {
        IndexFormat::U32
    };
    let depth_indices = push_indices(&mut builder, depth_format, &depth.indices);

    let clips = rig
        .baked
        .iter()
        .map(|baked| {
            let m: Vec<[f32; 12]> = baked.matrices.iter().map(|m| m.to_3x4()).collect();
            let s: Vec<[f32; 12]> = baked.sockets.iter().map(|m| m.to_3x4()).collect();
            Clip {
                name: baked.animation.name.clone(),
                duration: baked.animation.duration as f32,
                frame_count: baked.frames as u32,
                matrices: builder.push(&m),
                sockets: builder.push(&s),
            }
        })
        .collect();

    let meta = ModelMeta {
        asset: source.asset.to_owned(),
        rest_bounds: aabb(rest_bounds),
        bounds: aabb(culling),
        position_min: quant.position_min.map(|v| v as f32),
        position_extent: quant.position_extent.map(|v| v as f32),
        uv_min: quant.uv_min.map(|v| v as f32),
        uv_extent: quant.uv_extent.map(|v| v as f32),
        vertex_count: vertices.len() as u32,
        vertices: vertices_span,
        colors: colors_span,
        leaves: leaves_span,
        lightmap_uvs: lightmap_uvs_span,
        tangents: tangents_span,
        skin: skin_span,
        index_format,
        indices: indices_span,
        sections: merged.sections,
        depth: DepthStream {
            vertex_count: depth.positions.len() as u32,
            positions: depth_positions,
            skin: depth_skin,
            index_format: depth_format,
            index_count: depth.full,
            indices: depth_indices,
            masked: depth.masked,
        },
        lods,
        materials,
        skeleton: animated.then_some(Skeleton {
            joints: rig.joints,
            ragdoll,
        }),
        clips,
        states,
        sockets: rig
            .sockets
            .iter()
            .zip(&rig.socket_rest)
            .map(|(s, m)| Socket {
                name: s.name.clone(),
                node: nodes[s.node].name.clone(),
                rest: m.to_3x4(),
                joint: palette
                    .iter()
                    .position(|(p, _)| *p == s.node)
                    .map(|i| i as u32)
                    .or_else(|| ancestor_in(nodes, s.node, palette)),
            })
            .collect(),
        wind,
        plant_height,
        ground: frame.ground,
        ground_offset: (frame.soil * frame.scale) as f32,
        canopy: source.published.is_some_and(|p| p.canopy.is_some()),
        prototype: prototype(source),
    };
    builder.finish(EntryKind::Model, &meta)
}

struct Quantiser {
    position_min: [f64; 3],
    position_extent: [f64; 3],
    uv_min: [f64; 2],
    uv_extent: [f64; 2],
}

impl Quantiser {
    fn new(bounds: (Vec3, Vec3), uvs: &[[f64; 2]]) -> Self {
        let (mut uv_min, mut uv_max) = ([f64::MAX; 2], [f64::MIN; 2]);
        for uv in uvs {
            for k in 0..2 {
                uv_min[k] = uv_min[k].min(uv[k]);
                uv_max[k] = uv_max[k].max(uv[k]);
            }
        }
        if uvs.is_empty() {
            (uv_min, uv_max) = ([0.0; 2], [1.0; 2]);
        }
        Self {
            position_min: bounds.0,
            position_extent: std::array::from_fn(|k| (bounds.1[k] - bounds.0[k]).max(1e-6)),
            uv_min,
            uv_extent: std::array::from_fn(|k| (uv_max[k] - uv_min[k]).max(1e-6)),
        }
    }

    fn position(&self, p: Vec3, bend: f64) -> [u16; 4] {
        let q = |k: usize| unorm16((p[k] - self.position_min[k]) / self.position_extent[k]);
        [q(0), q(1), q(2), unorm16(bend)]
    }

    fn uv(&self, uv: [f64; 2]) -> [u16; 2] {
        std::array::from_fn(|k| unorm16((uv[k] - self.uv_min[k]) / self.uv_extent[k]))
    }
}

fn unorm16(v: f64) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16
}

fn push_indices(
    builder: &mut BlobBuilder,
    format: IndexFormat,
    indices: &[u32],
) -> canopy_assets::Span {
    match format {
        IndexFormat::U16 => {
            let short: Vec<u16> = indices.iter().map(|&i| i as u16).collect();
            builder.push(&short)
        }
        IndexFormat::U32 => builder.push(indices),
    }
}
