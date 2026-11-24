//! The model's joints: the palette of skin joints and rigidly animated nodes, the
//! skeleton, its sockets, the clips baked to model-space matrices, and the animation
//! states that name them.

use super::{
    Frame, ModelSource,
    scene::{GlbScene, Level, Prim},
    streams::Stream,
};
use crate::{
    anim::{self, Animation, Node},
    diag::Diagnostics,
    math::{Mat4, Vec3},
};
use canopy_assets::{AnimationEvent, AnimationState, CLIP_FRAME_RATE, Joint};

/// The joint palette: (node, inverse bind matrix) per joint of the skin stream.
pub(super) type Palette = Vec<(usize, Mat4)>;

/// The palette entry of `node` bound by `inverse_bind`, added when new.
fn palette_index(palette: &mut Palette, node: usize, inverse_bind: Mat4) -> usize {
    if let Some(i) = palette
        .iter()
        .position(|(n, m)| *n == node && *m == inverse_bind)
    {
        return i;
    }
    palette.push((node, inverse_bind));
    palette.len() - 1
}

/// The joint palette of an animated model: skin joints, plus rigidly animated mesh nodes;
/// every primitive learns its palette entries. A level's joints and rigid nodes are the
/// full model's of the same name.
pub(super) fn palette(
    prims: &mut [Prim],
    levels: &mut [Level],
    rest: &[Mat4],
    diags: &mut Diagnostics,
) -> Option<Palette> {
    let mut palette = Palette::new();
    for prim in prims.iter_mut() {
        prim.palette_map = match &prim.skin {
            Some(skin) => skin
                .joints
                .iter()
                .map(|&(node, ibm)| palette_index(&mut palette, node, ibm))
                .collect(),
            None => vec![palette_index(
                &mut palette,
                prim.node,
                rest[prim.node].inverse(),
            )],
        };
    }
    for level in levels.iter_mut() {
        let (map, nodes_of) = (&level.node_map, &level.names);
        for prim in &mut level.prims {
            let full = |node: usize, diags: &mut Diagnostics| {
                let found = map[node];
                if found.is_none() {
                    diags.error(format!(
                        "level of detail {}: node {:?} is not in the model",
                        level.name, nodes_of[node]
                    ));
                }
                found
            };
            prim.palette_map = match &prim.skin {
                Some(skin) => {
                    let mut out = Vec::with_capacity(skin.joints.len());
                    for &(node, ibm) in &skin.joints {
                        out.push(palette_index(&mut palette, full(node, diags)?, ibm));
                    }
                    out
                }
                None => {
                    let node = full(prim.node, diags)?;
                    vec![palette_index(&mut palette, node, rest[node].inverse())]
                }
            };
        }
    }
    if palette.len() > 256 {
        diags.error(format!(
            "{} joints; at most 256 fit the skin stream",
            palette.len()
        ));
        return None;
    }
    Some(palette)
}

/// A clip sampled at the clip frame rate: per frame, every palette joint's skinning
/// matrix and every socket's transform, in model space.
pub(super) struct Baked<'a> {
    pub(super) animation: &'a Animation,
    pub(super) frames: usize,
    pub(super) matrices: Vec<Mat4>,
    pub(super) sockets: Vec<Mat4>,
}

/// The skeleton, its sockets and the baked clips.
pub(super) struct Rig<'a> {
    pub(super) joints: Vec<Joint>,
    pub(super) sockets: Vec<SocketSource>,
    /// Each socket's rest transform in model space.
    pub(super) socket_rest: Vec<Mat4>,
    pub(super) baked: Vec<Baked<'a>>,
}

/// The skeleton of `palette`, the model's sockets and its clips baked in model space.
pub(super) fn rig<'a>(
    source: &ModelSource,
    scene: &GlbScene,
    palette: &Palette,
    animations: &'a [Animation],
    frame: &Frame,
    diags: &mut Diagnostics,
) -> Rig<'a> {
    let (nodes, rest) = (&scene.nodes, &scene.rest);
    let fold = frame.fold;
    let joints: Vec<Joint> = palette
        .iter()
        .map(|&(node, _)| Joint {
            name: nodes[node].name.clone(),
            parent: ancestor_in(nodes, node, palette),
            origin: (fold * rest[node])
                .transform_point([0.0; 3])
                .map(|v| v as f32),
        })
        .collect();
    let sockets = sockets(source, nodes, &scene.order, diags);
    let socket_rest: Vec<Mat4> = sockets
        .iter()
        .map(|s| fold * rest[s.node] * Mat4::translation(s.offset))
        .collect();
    let mut baked = Vec::new();
    for animation in animations {
        let times = anim::frame_times(animation.duration, f64::from(CLIP_FRAME_RATE));
        let mut matrices = Vec::with_capacity(times.len() * palette.len());
        let mut socket_frames = Vec::with_capacity(times.len() * sockets.len());
        for &t in &times {
            let globals = anim::globals(nodes, &animation.locals(nodes, t));
            for &(node, ibm) in palette {
                matrices.push(fold * globals[node] * ibm * frame.unfold);
            }
            for s in &sockets {
                socket_frames.push(fold * globals[s.node] * Mat4::translation(s.offset));
            }
        }
        baked.push(Baked {
            animation,
            frames: times.len(),
            matrices,
            sockets: socket_frames,
        });
    }
    for animation in animations {
        let moved = animation.animated_nodes().any(|n| {
            palette.iter().any(|&(p, _)| affects(nodes, n, p))
                || sockets.iter().any(|s| affects(nodes, n, s.node))
        });
        if !moved {
            diags.warn(format!("clip {} moves no joint or socket", animation.name));
        }
    }
    Rig {
        joints,
        sockets,
        socket_rest,
        baked,
    }
}

/// Whether moving node `moved` moves node `node` (it is `node` or an ancestor of it).
fn affects(nodes: &[Node], moved: usize, node: usize) -> bool {
    let mut current = Some(node);
    while let Some(n) = current {
        if n == moved {
            return true;
        }
        current = nodes[n].parent;
    }
    false
}

/// The ragdoll of a unit or creature (D114): parts fitted to the skin, held equipment
/// (rigid nodes) loose.
pub(super) fn ragdoll(
    rig: &Rig,
    prims: &[Prim],
    stream: &Stream,
    height: f64,
) -> Option<canopy_assets::Ragdoll> {
    let mut rigid = vec![false; rig.joints.len()];
    for prim in prims.iter().filter(|p| p.skin.is_none()) {
        if let Some(&i) = prim.palette_map.first() {
            rigid[i] = true;
        }
    }
    crate::ragdoll::fit(&rig.joints, &stream.positions, &stream.skin, &rigid, height)
}

/// The palette entry of the nearest ancestor of `node` in the palette.
pub(super) fn ancestor_in(nodes: &[Node], node: usize, palette: &[(usize, Mat4)]) -> Option<u32> {
    let mut current = nodes[node].parent;
    while let Some(n) = current {
        if let Some(i) = palette.iter().position(|(p, _)| *p == n) {
            return Some(i as u32);
        }
        current = nodes[n].parent;
    }
    None
}

pub(super) struct SocketSource {
    pub(super) name: String,
    pub(super) node: usize,
    offset: Vec3,
}

/// Declared sockets plus nodes named `socket*` (the old game's convention).
fn sockets(
    source: &ModelSource,
    nodes: &[Node],
    order: &[usize],
    diags: &mut Diagnostics,
) -> Vec<SocketSource> {
    let mut out: Vec<SocketSource> = Vec::new();
    let declared = source.capabilities().and_then(|c| c.sockets.as_ref());
    for socket in declared.into_iter().flatten() {
        match order.iter().find(|&&i| nodes[i].name == socket.node) {
            Some(&node) => out.push(SocketSource {
                name: socket.name.to_string(),
                node,
                offset: socket.offset,
            }),
            None => diags.warn(format!(
                "socket {} names missing node {:?}",
                socket.name, socket.node
            )),
        }
    }
    for &i in order {
        let name = &nodes[i].name;
        let conventional = name.len() >= 6 && name[..6].eq_ignore_ascii_case("socket");
        if conventional && !out.iter().any(|s| s.node == i) && !out.iter().any(|s| &s.name == name)
        {
            out.push(SocketSource {
                name: name.clone(),
                node: i,
                offset: [0.0; 3],
            });
        }
    }
    out
}

/// The asset's animation states, each bound to its clip with its events in clip time.
pub(super) fn states(
    source: &ModelSource,
    animations: &[Animation],
    diags: &mut Diagnostics,
) -> Vec<AnimationState> {
    let declared = source.capabilities().and_then(|c| c.animations.as_ref());
    let mut out = Vec::new();
    for state in declared.into_iter().flatten() {
        let Some(clip) = animations.iter().position(|a| a.name == state.clip) else {
            diags.warn(format!(
                "animation {} names missing clip {:?}",
                state.semantic, state.clip
            ));
            continue;
        };
        let duration = animations[clip].duration;
        let events = state
            .events
            .iter()
            .map(|e| {
                if e.time < 0.0 || e.time > duration + 1e-3 {
                    diags.warn(format!(
                        "animation {}: event {} at {:.3}s is outside the {:.3}s clip",
                        state.semantic, e.name, e.time, duration
                    ));
                }
                AnimationEvent {
                    name: e.name.to_string(),
                    time: if duration > 0.0 {
                        (e.time / duration).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        out.push(AnimationState {
            semantic: state.semantic.to_string(),
            clip: clip as u32,
            looping: state.looping,
            nominal_speed: state.nominal_speed.map(|s| s as f32),
            events,
        });
    }
    out
}
