//! `@effects`: the effects as the runtime plays them (D113). The cooker
//! (`canopy_cook::effects`, `canopy_cook::graphs`) writes this table from the packages'
//! `effects/`: every layer is an effect graph compiled to WGSL kernels for the GPU, with
//! what the CPU plays of it (lights, models, sounds: [`canopy_fx::track`]). Times are
//! seconds; textures and models are pack entry names.

use serde::{Deserialize, Serialize};

/// Entry name of the effect table.
pub const EFFECTS_ENTRY: &str = "@effects";

/// Every published effect, sorted by id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EffectTable {
    pub effects: Vec<CookedEffect>,
}

impl EffectTable {
    pub fn find(&self, id: &str) -> Option<usize> {
        self.effects
            .binary_search_by(|e| e.id.as_str().cmp(id))
            .ok()
    }
}

/// One effect: layers on a shared timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CookedEffect {
    pub id: String,
    /// Seconds of one period of the timeline.
    pub duration: f32,
    /// The timeline repeats every `duration`.
    pub looping: bool,
    /// Enabled layers, compiled; those born of another layer's events
    /// ([`EffectLayer::parent`]) come with their parent, the others are cued.
    pub layers: Vec<EffectLayer>,
}

/// A layer of an effect (D113, docs/effect-graph.md): where and when it plays, its
/// compiled kernels and what the runtime needs to run and draw them
/// (`canopy_fx::compile`), and what the CPU plays of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectLayer {
    pub id: String,
    /// Seconds after the event.
    pub start: f32,
    /// Anchored at the source (caster) rather than the binding's anchor.
    pub at_source: bool,
    /// Particles move with their anchored unit.
    pub follow: bool,
    pub offset: [f32; 3],
    /// Plays as long as its cue lasts (a status, a finite binding's end), not the effect.
    pub sustain: bool,
    /// The emitter moves through a still world: particles stay where they are born as it
    /// moves on (a trail behind a walking unit).
    pub world: bool,
    /// The emitter travels from the caster to the target.
    pub travel: Option<CookedTravel>,
    /// What the CPU plays of it: lights, models and sounds (`canopy_fx::track`).
    pub track: Option<canopy_fx::track::Track>,
    /// The `birth` and `update` kernels with their prelude.
    pub wgsl: String,
    /// Vec4s per particle record.
    pub stride: u32,
    /// Particles an instance holds at once.
    pub capacity: u32,
    pub spawners: Vec<CookedSpawner>,
    pub renderers: Vec<CookedRenderer>,
    /// Effect parameters in the order the layer uniform carries them.
    pub parameters: Vec<String>,
    /// Seconds the longest particle lives (an ended instance lingers this long).
    pub max_life: f32,
    /// The event channels it writes (its Emit event nodes), in channel order.
    pub channels: Vec<CookedChannel>,
    /// The layer and Emit event node it is born of, as authored.
    pub listens: Option<(String, String)>,
    /// Resolved by `canopy_cook::graphs::link_events`: the layer it is born of, which of
    /// its channels, and the child slots each parent particle owns. Such a layer has no
    /// cue of its own: its parent's instance steps it.
    pub parent: Option<CookedParent>,
}

impl EffectLayer {
    /// Whether the GPU simulates it: it draws, or other layers are born of its events.
    pub fn simulated(&self) -> bool {
        !self.renderers.is_empty() || !self.channels.is_empty()
    }

    /// Whether it lights the scene (its cues take a share of the effect lights).
    pub fn lights(&self) -> bool {
        self.outputs()
            .any(|o| matches!(o, canopy_fx::track::Output::Light { .. }))
    }

    /// The model its Mesh draws (a pack entry), with the clip it plays.
    pub fn model(&self) -> Option<(&str, Option<&str>)> {
        self.outputs().find_map(|o| match o {
            canopy_fx::track::Output::Mesh { model, clip, .. } => {
                Some((model.as_str(), clip.as_deref()))
            }
            _ => None,
        })
    }

    fn outputs(&self) -> impl Iterator<Item = &canopy_fx::track::Output> {
        self.track.iter().flat_map(|t| &t.outputs)
    }
}

/// An emitter travelling from the caster to the target over `duration` seconds (a
/// delivery's flight when the binding takes its duration from it), `arc` metres high at
/// the middle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CookedTravel {
    pub duration: f32,
    pub arc: f32,
    /// Falls onto the target from this many metres above it (0: flies from the caster).
    pub drop: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum EventWhen {
    Death,
    Birth,
    Interval,
    Distance,
    Step,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CookedChannel {
    pub node: String,
    pub when: EventWhen,
    /// Seconds or metres between interval and distance events.
    pub interval: f32,
    pub max_count: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookedParent {
    /// The layer it is born of, in [`CookedEffect::layers`].
    pub layer: u32,
    pub channel: u32,
    pub per_parent: u32,
}

/// Vec4s of one event record in the particle pool.
pub const EVENT_VEC4S: u32 = canopy_fx::compile::EVENT_VEC4S;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CookedSpawner {
    /// `count` particles `time` seconds into the layer, again every `every` seconds while
    /// the effect plays (0: once).
    Burst { count: f32, time: f32, every: f32 },
    /// `rate` a second from `start` for `duration` seconds (0: while the effect plays).
    Rate {
        rate: f32,
        start: f32,
        duration: f32,
    },
    /// As `Rate`, times a curve over the stream's span (even samples from its start to
    /// its end): a spray that tapers off.
    Curved {
        rate: f32,
        start: f32,
        duration: f32,
        curve: [f32; canopy_fx::compile::RATE_SAMPLES],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BillboardMode {
    Camera,
    Axis,
    Spheroid,
    Plane,
    Velocity,
    /// An open column around the axis.
    Column,
    /// A strip through the particles in the order they were born.
    Ribbon,
}

/// `(at, linear rgb)` keys of a ramp.
pub type ColourCurve = Vec<(f32, [f32; 3])>;

/// A renderer of a layer; each particle's position, size, colour, axis, rotation, frame
/// and shading come from the layer's part records.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CookedRenderer {
    /// Pack entry of the texture (`None`: a soft white disc).
    pub texture: Option<String>,
    pub mode: BillboardMode,
    pub additive: bool,
    /// Bends the scene behind instead of drawing colour (heat haze).
    pub distort: bool,
    /// Soft-particle distance, metres.
    pub soft: f32,
    /// Flipbook columns and rows.
    pub flipbook: [u32; 2],
    /// Flipbook frames cross-fade into the next.
    pub crossfade: bool,
    /// How much the densest part of each sprite burns white (0–1).
    pub core: f32,
    /// Colours the texture's brightness.
    pub ramp: Option<ColourCurve>,
    /// Width of the eroding edge.
    pub softness: f32,
    /// The sprite's height as a share of its width.
    pub aspect: f32,
    /// A column's top as a share of its foot's width.
    pub taper: f32,
}
