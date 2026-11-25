//! The frame graph: every GPU step of a frame as an ordered list of passes, each naming the
//! resources it reads and writes (renderer §4.1).
//!
//! The graph is built when the world, the atmosphere or the quality changes, and checked:
//! every resource a pass reads was written by an earlier pass (or is imported from outside
//! the frame), and every written resource is read later or is one of the frame's outputs.
//! The renderer records the passes in this order, one recorder a [`PassId`]; profiling (CPU
//! spans and GPU timestamps) is per pass. What the graph does not decide is how the passes
//! are spread over command encoders ([`Encoder`]) and which pass may ride in the one before
//! it ([`Pass::joins_previous`]).

use std::fmt;

/// A resource passed between passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Resource {
    /// Per-view lists of visible static instances and their indirect draw arguments, and
    /// the grass blades in view.
    VisibleStatics,
    /// Joint palettes of the frame's posed live models.
    Palettes,
    /// The sun's depth map.
    ShadowMap,
    /// The occlusion prepass's normals and view depth.
    Normals,
    /// The screen-space ambient occlusion's result (in the world data buffer).
    Occlusion,
    /// HDR scene colour.
    SceneColor,
    /// Scene depth, and the linear depth of opaque surfaces.
    SceneDepth,
    /// Copies of the scene's colour and linear depth, for what looks through the scene
    /// (water, drops, distortion).
    SceneCopy,
    /// The effect graphs' particles, stepped this frame (D113).
    Particles,
    /// The bloom mip chain.
    Bloom,
    /// The fog of war's blurred sight.
    Sight,
    /// The presented (or captured) image.
    Output,
    /// The minimap image the HUD shows.
    Minimap,
    /// The selection portrait image the HUD shows.
    Portrait,
}

impl Resource {
    /// Images the frame hands out rather than reads itself.
    pub fn is_output(self) -> bool {
        matches!(self, Self::Output | Self::Minimap | Self::Portrait)
    }
}

impl fmt::Display for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// What kind of GPU work a pass records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassKind {
    Compute,
    Render,
    /// Texture copies only.
    Copy,
}

/// The passes of the world frame, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PassId {
    /// GPU culling of the placed models for both views, and the grass blades in view.
    Cull,
    /// The live models' joint palettes.
    Skin,
    /// The sun's two shadow cascades.
    Shadow,
    /// Everything opaque the forward pass shades, as normals and depth (Unreal's prepass):
    /// the occlusion reads it and the forward pass keeps its depth.
    OcclusionPrepass,
    /// Unreal's screen-space ambient occlusion.
    Occlusion,
    /// The lit scene: ground, cliffs, details, placed and live models.
    Forward,
    /// The scene's colour and depth copied for what looks through it.
    SceneCopy,
    /// The water (Unreal's Single Layer Water) and what is drawn over it: blended models,
    /// the world UI on the ground, the weather.
    Water,
    /// The effect graphs' particles stepped (D113).
    Simulate,
    /// The scene's colour copied for the effects that bend it (distortion; nothing is
    /// copied in a frame without one).
    Distortion,
    /// Particles, decals and ribbons over the scene, reading its depth.
    Effects,
    Bloom,
    /// The fog of war's sight, blurred.
    Sight,
    /// The final pass: fog of war, exposure, tone curve, grade, anti-aliasing and sharpen.
    Post,
    /// The world UI overlay: bars, labels, badges.
    WorldUi,
    Minimap,
    Portrait,
    /// The game UI (HUD, menus, tooltips) over the finished frame.
    Ui,
}

impl PassId {
    /// The name profiling and the benchmark show.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cull => "cull",
            Self::Skin => "skin",
            Self::Shadow => "shadow",
            Self::OcclusionPrepass => "occlusion_prepass",
            Self::Occlusion => "occlusion",
            Self::Forward => "forward",
            Self::SceneCopy => "scene_copy",
            Self::Water => "water",
            Self::Simulate => "simulate",
            Self::Distortion => "distortion",
            Self::Effects => "effects",
            Self::Bloom => "bloom",
            Self::Sight => "sight",
            Self::Post => "post",
            Self::WorldUi => "world_ui",
            Self::Minimap => "minimap",
            Self::Portrait => "portrait",
            Self::Ui => "ui",
        }
    }
}

/// The command encoder a pass is recorded into: a frame is recorded into a few encoders of
/// similar cost, finished in parallel ([`crate::encode`]); a pass whose encoder differs from
/// the pass before it starts a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoder {
    /// The uploads' copies and the culling.
    Cull,
    Shadow,
    /// The scene up to the water: the render thread finishes it itself, the largest.
    Scene,
    /// The effects and bloom.
    Effects,
    /// The final pass and what follows it.
    Finish,
}

/// One pass: what it is, the resources it reads and writes, and how it is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pass {
    pub id: PassId,
    pub kind: PassKind,
    pub encoder: Encoder,
    /// Recorded inside the pass before it when passes are neither timed nor isolated (the
    /// skinning in the culling's compute pass; the world UI overlay in the final pass, so the
    /// output is stored once).
    pub joins_previous: bool,
    pub reads: Vec<Resource>,
    pub writes: Vec<Resource>,
}

impl Pass {
    pub fn new(id: PassId, kind: PassKind, encoder: Encoder) -> Self {
        Self {
            id,
            kind,
            encoder,
            joins_previous: false,
            reads: Vec::new(),
            writes: Vec::new(),
        }
    }

    pub fn reads(mut self, resources: &[Resource]) -> Self {
        self.reads.extend_from_slice(resources);
        self
    }

    pub fn writes(mut self, resources: &[Resource]) -> Self {
        self.writes.extend_from_slice(resources);
        self
    }

    fn joining(mut self) -> Self {
        self.joins_previous = true;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GraphError {
    #[error("pass {pass:?} reads {resource} before any pass writes it")]
    ReadBeforeWrite { pass: PassId, resource: Resource },
    #[error("{resource} written by {pass:?} is never read")]
    Unused { pass: PassId, resource: Resource },
    #[error("pass {0:?} is in the frame twice")]
    Duplicate(PassId),
    #[error("no pass writes the output")]
    NoOutput,
}

/// A checked, ordered frame graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameGraph {
    passes: Vec<Pass>,
}

impl FrameGraph {
    /// Checks `passes` in order. `imported` resources exist before the frame starts.
    pub fn new(passes: Vec<Pass>, imported: &[Resource]) -> Result<Self, GraphError> {
        let mut written: Vec<Resource> = imported.to_vec();
        for (i, pass) in passes.iter().enumerate() {
            if passes[..i].iter().any(|p| p.id == pass.id) {
                return Err(GraphError::Duplicate(pass.id));
            }
            if let Some(&resource) = pass.reads.iter().find(|r| !written.contains(r)) {
                return Err(GraphError::ReadBeforeWrite {
                    pass: pass.id,
                    resource,
                });
            }
            written.extend(pass.writes.iter().copied());
        }
        for (i, pass) in passes.iter().enumerate() {
            for &resource in &pass.writes {
                let read_later = passes[i + 1..].iter().any(|p| p.reads.contains(&resource));
                if !resource.is_output() && !read_later {
                    return Err(GraphError::Unused {
                        pass: pass.id,
                        resource,
                    });
                }
            }
        }
        if !passes.iter().any(|p| p.writes.contains(&Resource::Output)) {
            return Err(GraphError::NoOutput);
        }
        Ok(Self { passes })
    }

    pub fn passes(&self) -> &[Pass] {
        &self.passes
    }

    /// Whether the frame has the pass `id`.
    pub fn has(&self, id: PassId) -> bool {
        self.passes.iter().any(|p| p.id == id)
    }
}

/// Optional parts of the world frame: what the world has, what the atmosphere uses and what
/// the quality settings allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameFeatures {
    pub bloom: bool,
    /// Screen-space ambient occlusion (the atmosphere's, over placed models).
    pub occlusion: bool,
    /// Something looks through the scene: water, or drops (D227).
    pub water: bool,
    /// The fog of war's sight (the atmosphere's).
    pub sight: bool,
    /// The HUD's minimap image.
    pub minimap: bool,
    /// The HUD's selection portrait image.
    pub portrait: bool,
}

/// The world frame (renderer §4.1): GPU culling of statics for both views, the joint
/// palettes of the live models, the sun shadow cascades, the occlusion prepass and the
/// occlusion when the atmosphere has it, the forward HDR pass (one sample a pixel, with
/// linear depth), the scene copied for the water and what is drawn over it, the effects,
/// bloom when the atmosphere has it, the sight and the final pass (fog of war, tone map,
/// grade, anti-aliasing and sharpen) into the output, the world UI overlay on it, the HUD's
/// minimap and portrait images, then the game UI over everything.
pub fn world_frame(features: FrameFeatures) -> FrameGraph {
    use Encoder as E;
    use PassId as P;
    use PassKind::*;
    use Resource as R;
    let mut list = vec![
        Pass::new(P::Cull, Compute, E::Cull).writes(&[R::VisibleStatics]),
        Pass::new(P::Skin, Compute, E::Cull)
            .joining()
            .writes(&[R::Palettes]),
        Pass::new(P::Shadow, Render, E::Shadow)
            .reads(&[R::VisibleStatics, R::Palettes])
            .writes(&[R::ShadowMap]),
    ];
    let mut forward_reads = vec![R::VisibleStatics, R::Palettes, R::ShadowMap];
    if features.occlusion {
        list.push(
            Pass::new(P::OcclusionPrepass, Render, E::Scene)
                .reads(&[R::VisibleStatics, R::Palettes])
                .writes(&[R::Normals, R::SceneDepth]),
        );
        list.push(
            Pass::new(P::Occlusion, Compute, E::Scene)
                .reads(&[R::Normals, R::SceneDepth])
                .writes(&[R::Occlusion]),
        );
        forward_reads.extend([R::Occlusion, R::SceneDepth]);
    }
    list.push(
        Pass::new(P::Forward, Render, E::Scene)
            .reads(&forward_reads)
            .writes(&[R::SceneColor, R::SceneDepth]),
    );
    if features.water {
        list.push(
            Pass::new(P::SceneCopy, Copy, E::Scene)
                .reads(&[R::SceneColor, R::SceneDepth])
                .writes(&[R::SceneCopy]),
        );
        list.push(
            Pass::new(P::Water, Render, E::Scene)
                .reads(&[R::SceneCopy, R::SceneDepth])
                .writes(&[R::SceneColor]),
        );
    }
    list.push(Pass::new(P::Simulate, Compute, E::Effects).writes(&[R::Particles]));
    list.push(
        Pass::new(P::Distortion, Copy, E::Effects)
            .reads(&[R::SceneColor])
            .writes(&[R::SceneCopy]),
    );
    list.push(
        Pass::new(P::Effects, Render, E::Effects)
            .reads(&[R::SceneColor, R::SceneDepth, R::SceneCopy, R::Particles])
            .writes(&[R::SceneColor]),
    );
    let mut post_reads = vec![R::SceneColor, R::SceneDepth];
    if features.bloom {
        list.push(
            Pass::new(P::Bloom, Render, E::Effects)
                .reads(&[R::SceneColor])
                .writes(&[R::Bloom]),
        );
        post_reads.push(R::Bloom);
    }
    if features.sight {
        list.push(Pass::new(P::Sight, Render, E::Finish).writes(&[R::Sight]));
        post_reads.push(R::Sight);
    }
    list.push(
        Pass::new(P::Post, Render, E::Finish)
            .reads(&post_reads)
            .writes(&[R::Output]),
    );
    list.push(
        Pass::new(P::WorldUi, Render, E::Finish)
            .joining()
            .reads(&[R::Output])
            .writes(&[R::Output]),
    );
    if features.minimap {
        list.push(Pass::new(P::Minimap, Render, E::Finish).writes(&[R::Minimap]));
    }
    if features.portrait {
        list.push(
            Pass::new(P::Portrait, Render, E::Finish)
                .reads(&[R::Palettes])
                .writes(&[R::Portrait]),
        );
    }
    list.push(
        Pass::new(P::Ui, Render, E::Finish)
            .reads(&[R::Output])
            .writes(&[R::Output]),
    );
    FrameGraph::new(list, &[]).expect("the world frame graph is well formed")
}

#[cfg(test)]
mod tests {
    use super::*;
    use PassKind::*;
    use Resource::*;

    #[test]
    fn every_world_frame_is_well_formed_and_in_order() {
        let names = |f: FrameFeatures| -> Vec<&str> {
            world_frame(f)
                .passes()
                .iter()
                .map(|p| p.id.name())
                .collect()
        };
        assert_eq!(
            names(FrameFeatures::default()),
            [
                "cull",
                "skin",
                "shadow",
                "forward",
                "simulate",
                "distortion",
                "effects",
                "post",
                "world_ui",
                "ui"
            ]
        );
        assert_eq!(
            names(FrameFeatures {
                bloom: true,
                occlusion: true,
                water: true,
                sight: true,
                minimap: true,
                portrait: true,
            }),
            [
                "cull",
                "skin",
                "shadow",
                "occlusion_prepass",
                "occlusion",
                "forward",
                "scene_copy",
                "water",
                "simulate",
                "distortion",
                "effects",
                "bloom",
                "sight",
                "post",
                "world_ui",
                "minimap",
                "portrait",
                "ui"
            ]
        );
    }

    #[test]
    fn reading_before_writing_is_refused_unless_imported() {
        let passes = || {
            vec![
                Pass::new(PassId::Post, Render, Encoder::Finish)
                    .reads(&[ShadowMap])
                    .writes(&[Output]),
                Pass::new(PassId::Shadow, Render, Encoder::Shadow).writes(&[ShadowMap]),
            ]
        };
        assert_eq!(
            FrameGraph::new(passes(), &[]).unwrap_err(),
            GraphError::ReadBeforeWrite {
                pass: PassId::Post,
                resource: ShadowMap
            }
        );
        let imported = vec![
            Pass::new(PassId::Post, Render, Encoder::Finish)
                .reads(&[ShadowMap])
                .writes(&[Output]),
        ];
        assert!(FrameGraph::new(imported, &[ShadowMap]).is_ok());
    }

    #[test]
    fn dead_writes_twice_listed_passes_and_missing_output_are_refused() {
        let dead = FrameGraph::new(
            vec![
                Pass::new(PassId::Cull, Compute, Encoder::Cull).writes(&[VisibleStatics]),
                Pass::new(PassId::Post, Render, Encoder::Finish).writes(&[Output]),
            ],
            &[],
        );
        assert!(matches!(
            dead,
            Err(GraphError::Unused {
                pass: PassId::Cull,
                ..
            })
        ));
        let no_output = FrameGraph::new(vec![Pass::new(PassId::Cull, Compute, Encoder::Cull)], &[]);
        assert_eq!(no_output, Err(GraphError::NoOutput));
        let twice = FrameGraph::new(
            vec![
                Pass::new(PassId::Post, Render, Encoder::Finish).writes(&[Output]),
                Pass::new(PassId::Post, Render, Encoder::Finish).writes(&[Output]),
            ],
            &[],
        );
        assert_eq!(twice, Err(GraphError::Duplicate(PassId::Post)));
    }
}
