//! Levels of detail (simplified, or measured hand-made ones) and the welded shadow
//! stream every level draws its depth from.

use super::{scene::Level, streams::Stream};
use crate::math::Vec3;
use canopy_assets::{AlphaMode, Lod, Material, Section, SkinVertex, Vertex};
use std::collections::HashMap;

pub(super) struct Depth {
    pub(super) positions: Vec<[u16; 4]>,
    pub(super) skin: Option<Vec<SkinVertex>>,
    /// The full mesh's indices, then every level of detail's.
    pub(super) indices: Vec<u32>,
    /// Indices of the full mesh.
    pub(super) full: u32,
    pub(super) masked: Vec<u32>,
}

/// Welds the opaque shadow casters into one position (and skin) stream, and gives every
/// level of detail its depth index range over the same welded vertices.
pub(super) fn depth_stream(
    vertices: &[Vertex],
    skin: Option<&[SkinVertex]>,
    indices: &[u32],
    sections: &[Section],
    materials: &[Material],
    lods: &mut [Lod],
) -> Depth {
    let mut depth = Depth {
        positions: Vec::new(),
        skin: skin.map(|_| Vec::new()),
        indices: Vec::new(),
        full: 0,
        masked: Vec::new(),
    };
    let mut welded: HashMap<([u16; 4], SkinVertex), u32> = HashMap::new();
    let casters: Vec<usize> = (0..sections.len())
        .filter(|&s| {
            let material = &materials[sections[s].material as usize];
            material.casts_shadow && material.alpha == AlphaMode::Opaque
        })
        .collect();
    depth.masked = (0..sections.len())
        .filter(|&s| {
            let material = &materials[sections[s].material as usize];
            material.casts_shadow && material.alpha == AlphaMode::Mask
        })
        .map(|s| s as u32)
        .collect();
    let mut weld = |depth: &mut Depth, section: &Section, first: u32, count: u32| {
        for &local in &indices[first as usize..(first + count) as usize] {
            let v = (section.base_vertex + local) as usize;
            let skin_vertex = skin.map_or(SkinVertex::default(), |s| s[v]);
            let key = (vertices[v].position, skin_vertex);
            let index = *welded.entry(key).or_insert_with(|| {
                depth.positions.push(vertices[v].position);
                if let Some(s) = depth.skin.as_mut() {
                    s.push(skin_vertex);
                }
                depth.positions.len() as u32 - 1
            });
            depth.indices.push(index);
        }
    };
    for &s in &casters {
        let section = &sections[s];
        weld(
            &mut depth,
            section,
            section.first_index,
            section.index_count,
        );
    }
    depth.full = depth.indices.len() as u32;
    for lod in lods {
        let first = depth.indices.len() as u32;
        for &s in &casters {
            let [first_index, count] = lod.sections[s];
            weld(&mut depth, &sections[s], first_index, count);
        }
        lod.depth = [first, depth.indices.len() as u32 - first];
    }
    depth
}

/// Fewest triangles a model needs before it gets levels of detail.
const LOD_MIN_TRIANGLES: usize = 1024;
/// The deviation each level of detail may have, as a share of the model's size: each
/// level is the smallest mesh within it.
const LOD_ERRORS: [f64; 4] = [0.004, 0.012, 0.03, 0.07];

/// Simplified index lists (section-local, per section) for each level of detail with the
/// largest deviation of any section in model units, finest first. Levels that shrink the
/// previous one by less than a fifth are left out. Topology is kept: no piece vanishes
/// and seams stay closed, which bounds how far a level can shrink. Positions only: seams
/// (split UVs and normals) stay closed, as meshoptimizer keeps vertices sharing a
/// position together.
pub(super) fn simplify_levels(
    stream: &Stream,
    sections: &[Section],
    rest: (Vec3, Vec3),
) -> Vec<(f32, Vec<Vec<u32>>)> {
    let total: usize = sections.iter().map(|s| s.index_count as usize / 3).sum();
    if total < LOD_MIN_TRIANGLES {
        return Vec::new();
    }
    let size = (0..3)
        .map(|i| (rest.1[i] - rest.0[i]).powi(2))
        .sum::<f64>()
        .sqrt();
    let mut levels: Vec<(f32, Vec<Vec<u32>>)> = Vec::new();
    let mut previous = total;
    for share in LOD_ERRORS {
        let limit = (share * size) as f32;
        let options = meshopt::SimplifyOptions::ErrorAbsolute;
        let mut error = 0.0f32;
        let mut lists = Vec::with_capacity(sections.len());
        for section in sections {
            let base = section.base_vertex as usize;
            let positions: Vec<[f32; 3]> = stream.positions
                [base..base + section.vertex_count as usize]
                .iter()
                .map(|p| p.map(|v| v as f32))
                .collect();
            let first = section.first_index as usize;
            let indices = &stream.indices[first..first + section.index_count as usize];
            if indices.is_empty() {
                lists.push(Vec::new());
                continue;
            }
            let target = 3;
            let mut section_error = 0.0f32;
            let list = meshopt::simplify_decoder(
                indices,
                &positions,
                target,
                limit,
                options,
                Some(&mut section_error),
            );
            error = error.max(section_error);
            lists.push(list);
        }
        let triangles: usize = lists.iter().map(|l| l.len() / 3).sum();
        if triangles * 5 > previous * 4 {
            continue;
        }
        previous = triangles;
        levels.push((error, lists));
    }
    levels
}

/// The hand-made levels as (deviation from the full mesh, screen size, section-local
/// index lists per section). The deviation is measured both ways between the surfaces
/// (rest pose, model units), so a level without a screen size switches by it as a cooked
/// level does, and the shadow map picks every level by it.
pub(super) fn authored_levels(
    stream: &Stream,
    sections: &[Section],
    levels: &[Level],
    lists: Vec<Vec<Vec<u32>>>,
) -> Vec<(f32, Option<f32>, Vec<Vec<u32>>)> {
    let _span = tracing::debug_span!("authored_levels", levels = levels.len()).entered();
    let gather = |s: usize, list: &[u32], out: &mut Vec<[Vec3; 3]>| {
        let base = sections[s].base_vertex;
        for t in list.chunks_exact(3) {
            out.push([0, 1, 2].map(|k| stream.positions[(base + t[k]) as usize]));
        }
    };
    let mut full = Vec::new();
    for (s, section) in sections.iter().enumerate() {
        let first = section.first_index as usize;
        let list = &stream.indices[first..first + section.index_count as usize];
        gather(s, list, &mut full);
    }
    levels
        .iter()
        .zip(lists)
        .map(|(level, lists)| {
            let mut coarse = Vec::new();
            for (s, list) in lists.iter().enumerate() {
                gather(s, list, &mut coarse);
            }
            let error = crate::lod::deviation(&full, &coarse) as f32;
            (error, level.screen_size, lists)
        })
        .collect()
}
