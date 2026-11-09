//! What the live scene knows about each model it may show: clips, the animation state
//! table with its event times, sockets per frame and rest bounds, read from the pack's
//! model metadata. Models are numbered in the order they are first asked for; the
//! renderer loads the same list in the same order, so an index means the same model on
//! both sides (`canopy_render::actors`).

use canopy_assets::{CLIP_FRAME_RATE, Matrix3x4, Pack};
use std::{collections::BTreeMap, sync::Arc};

/// One baked clip.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipInfo {
    pub name: String,
    pub duration: f32,
    pub frames: u32,
    /// Socket transforms in model space, frame-major (`frame · sockets + socket`).
    pub sockets: Vec<Matrix3x4>,
}

/// A gameplay animation state.
#[derive(Debug, Clone, PartialEq)]
pub struct StateInfo {
    pub clip: u16,
    pub looping: bool,
    /// Normalised time of the first `hit` or `release` event, the contact point.
    pub contact: Option<f32>,
    /// Every authored event: name and normalised time.
    pub events: Vec<(String, f32)>,
    /// Ground speed (model metres per second) at which the clip plays at rate 1 without
    /// its feet sliding, when authored (`nominalSpeed`).
    pub nominal_speed: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelInfo {
    pub name: String,
    pub clips: Vec<ClipInfo>,
    pub states: BTreeMap<String, StateInfo>,
    /// Socket node names, in the pack's socket order.
    pub sockets: Vec<String>,
    /// Their model-space transforms at rest (the same order).
    pub socket_rest: Vec<Matrix3x4>,
    /// Bind-pose bounds (model space).
    pub rest_min: [f32; 3],
    pub rest_max: [f32; 3],
    /// Not in the pack: nothing is drawn, but entities using it are still tracked.
    pub missing: bool,
    /// Triangles of every section.
    pub triangles: u32,
    /// A `turret` node an aim turns: its pivot (model x, z) and, by socket, whether the
    /// socket turns with it.
    pub turret: Option<([f32; 2], Vec<bool>)>,
    /// How it falls when it dies (D114): units and creatures with a fitted ragdoll and a
    /// death clip.
    pub ragdoll: Option<Arc<crate::ragdoll::RagdollModel>>,
}

impl ModelInfo {
    /// Reads a model's metadata from the pack.
    pub fn read(pack: &Pack, name: &str) -> Self {
        let Ok(model) = pack.model(name) else {
            return Self {
                name: name.to_owned(),
                missing: true,
                ..Self::default()
            };
        };
        let meta = &model.meta;
        let clips = meta
            .clips
            .iter()
            .enumerate()
            .map(|(i, clip)| ClipInfo {
                name: clip.name.clone(),
                duration: clip.duration,
                frames: clip.frame_count,
                sockets: model.clip_sockets(i).to_vec(),
            })
            .collect();
        let states = meta
            .states
            .iter()
            .map(|s| {
                let contact = s
                    .events
                    .iter()
                    .find(|e| e.name == "hit" || e.name == "release")
                    .map(|e| e.time.clamp(0.0, 1.0));
                (
                    s.semantic.clone(),
                    StateInfo {
                        clip: s.clip as u16,
                        looping: s.looping,
                        contact,
                        events: s
                            .events
                            .iter()
                            .map(|e| (e.name.clone(), e.time.clamp(0.0, 1.0)))
                            .collect(),
                        nominal_speed: s.nominal_speed.filter(|v| *v > 0.0),
                    },
                )
            })
            .collect();
        let ragdoll = meta.skeleton.as_ref().and_then(|skeleton| {
            let ragdoll = skeleton.ragdoll.clone()?;
            let clip = meta.states.iter().find(|s| s.semantic == "death")?.clip as usize;
            let frames = meta.clips.get(clip)?.frame_count;
            let joints = skeleton.joints.len();
            let matrices = model.clip_matrices(clip).to_vec();
            (frames > 0 && matrices.len() == frames as usize * joints).then(|| {
                Arc::new(crate::ragdoll::RagdollModel {
                    ragdoll,
                    origins: skeleton.joints.iter().map(|j| j.origin).collect(),
                    joints,
                    frames,
                    matrices,
                    height: meta.rest_bounds.max[1] - meta.rest_bounds.min[1],
                })
            })
        });
        Self {
            ragdoll,
            name: name.to_owned(),
            clips,
            states,
            sockets: meta.sockets.iter().map(|s| s.node.clone()).collect(),
            socket_rest: meta.sockets.iter().map(|s| s.rest).collect(),
            rest_min: meta.rest_bounds.min,
            rest_max: meta.rest_bounds.max,
            missing: false,
            triangles: meta.sections.iter().map(|s| s.index_count / 3).sum(),
            turret: meta
                .skeleton
                .as_ref()
                .and_then(canopy_render::actors::Turret::of)
                .map(|t| {
                    let on = meta
                        .sockets
                        .iter()
                        .map(|s| s.joint.is_some_and(|j| t.contains(j)))
                        .collect();
                    (t.pivot, on)
                }),
        }
    }

    /// A model-space point of socket `node` turned by a turret's `aim` when the socket
    /// sits on the turret.
    pub fn aimed(&self, node: &str, point: glam::Vec3, aim: Option<f32>) -> glam::Vec3 {
        let (Some(aim), Some((pivot, on))) = (aim, &self.turret) else {
            return point;
        };
        let turns = self
            .sockets
            .iter()
            .position(|s| s == node)
            .is_some_and(|i| on.get(i).copied().unwrap_or(false));
        if !turns {
            return point;
        }
        let p = glam::Vec3::new(pivot[0], 0.0, pivot[1]);
        p + glam::Quat::from_rotation_y(aim) * (point - p)
    }

    /// Whether the model is animated by gameplay states (a character).
    pub fn is_character(&self) -> bool {
        !self.states.is_empty()
    }

    pub fn state(&self, semantic: &str) -> Option<&StateInfo> {
        self.states.get(semantic)
    }

    pub fn has(&self, semantic: &str) -> bool {
        self.states
            .get(semantic)
            .is_some_and(|s| usize::from(s.clip) < self.clips.len())
    }

    pub fn clip(&self, name: &str) -> Option<u16> {
        self.clips
            .iter()
            .position(|c| c.name == name)
            .map(|i| i as u16)
    }

    pub fn duration(&self, clip: u16) -> f32 {
        self.clips
            .get(usize::from(clip))
            .map_or(0.0, |c| c.duration)
    }

    /// A socket's model-space transform at `time` seconds into `clip` (nearest baked
    /// frame), by node name.
    pub fn socket(&self, node: &str, clip: u16, time: f32) -> Option<Matrix3x4> {
        let socket = self.sockets.iter().position(|s| s == node)?;
        let clip = self.clips.get(usize::from(clip))?;
        let count = self.sockets.len();
        let frame = ((time.max(0.0) * CLIP_FRAME_RATE).round() as usize)
            .min(clip.frames.saturating_sub(1) as usize);
        clip.sockets.get(frame * count + socket).copied()
    }

    /// A socket's transform at `time` into `clip`, or at rest when the model has no such
    /// clip (a model without animation still has its sockets).
    pub fn socket_or_rest(&self, node: &str, clip: u16, time: f32) -> Option<Matrix3x4> {
        if usize::from(clip) < self.clips.len() {
            return self.socket(node, clip, time);
        }
        let socket = self.sockets.iter().position(|s| s == node)?;
        self.socket_rest.get(socket).copied()
    }

    /// Rest height in model metres.
    pub fn height(&self) -> f32 {
        self.rest_max[1] - self.rest_min[1]
    }
}

/// Model `name` of `pack`, read once for every presenter of the process: each match, shot
/// and editor stage makes a presenter of its own, and reading the models a match preloads
/// took milliseconds each time. Kept for the pack read last (a new pack starts afresh).
/// The editor reads its models' bounds here too, to pick them under the pointer.
pub fn read_kept(pack: &Pack, name: &str) -> Arc<ModelInfo> {
    type Kept = (u64, BTreeMap<String, Arc<ModelInfo>>);
    static KEPT: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);
    let kept_info = |kept: &mut Option<Kept>| {
        let (id, infos) = kept.get_or_insert_with(|| (pack.id(), BTreeMap::new()));
        if *id != pack.id() {
            *id = pack.id();
            infos.clear();
        }
        infos.get(name).cloned()
    };
    if let Some(info) = kept_info(&mut KEPT.lock().unwrap_or_else(|e| e.into_inner())) {
        return info;
    }
    let info = Arc::new(ModelInfo::read(pack, name));
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    kept_info(&mut kept);
    if let Some((_, infos)) = kept.as_mut() {
        infos.insert(name.to_owned(), info.clone());
    }
    info
}

/// Every model the live scene has asked for, numbered.
#[derive(Debug, Clone, Default)]
pub struct ModelCatalog {
    infos: Vec<Arc<ModelInfo>>,
    by_name: BTreeMap<String, u32>,
    names: Arc<Vec<String>>,
}

impl ModelCatalog {
    /// The index of model `name`, reading it from `pack` the first time.
    pub fn index(&mut self, pack: Option<&Pack>, name: &str) -> u32 {
        if let Some(&i) = self.by_name.get(name) {
            return i;
        }
        let info = match pack {
            Some(pack) => read_kept(pack, name),
            None => Arc::new(ModelInfo {
                name: name.to_owned(),
                missing: true,
                ..ModelInfo::default()
            }),
        };
        if info.missing {
            tracing::warn!(model = name, "live model missing from the pack");
        }
        self.insert_shared(info)
    }

    /// Adds a model described directly (tests).
    pub fn insert(&mut self, info: ModelInfo) -> u32 {
        self.insert_shared(Arc::new(info))
    }

    fn insert_shared(&mut self, info: Arc<ModelInfo>) -> u32 {
        let i = self.infos.len() as u32;
        self.by_name.insert(info.name.clone(), i);
        Arc::make_mut(&mut self.names).push(info.name.clone());
        self.infos.push(info);
        i
    }

    pub fn get(&self, index: u32) -> &ModelInfo {
        &self.infos[index as usize]
    }

    /// A shared handle to model `index` (no copy of its clips and states).
    pub fn shared(&self, index: u32) -> Arc<ModelInfo> {
        self.infos[index as usize].clone()
    }

    pub fn find(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }

    /// Model entries by index; shared until a model is added.
    pub fn names(&self) -> &Arc<Vec<String>> {
        &self.names
    }

    pub fn len(&self) -> usize {
        self.infos.len()
    }

    pub fn is_empty(&self) -> bool {
        self.infos.is_empty()
    }
}
