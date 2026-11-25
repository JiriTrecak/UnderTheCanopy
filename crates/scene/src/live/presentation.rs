//! What one tick presents: the posed models ([`Actor`]) under their stable keys, the
//! static trees hidden, and what the world UI, the HUD and the sound mixer read of it
//! ([`Body`], [`Pop`], sound cues). Plain data, made by [`super::Presenter`] and
//! interpolated by [`crate::interpolate`]; nothing here decides what is shown.

use crate::{animation::Poses, effects::EffectSnapshot};
use glam::{Quat, Vec3};
use std::sync::Arc;

/// What a presented model is, the high bits of its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Part {
    Entity = 0,
    Corpse = 1,
    Scaffold = 2,
    Cargo = 3,
    Tree = 4,
    Missile = 5,
    Shell = 6,
}

/// A stable identity across ticks: part, layer and id. Keys sort by part first, so the
/// entities' actors lead a sorted list.
pub fn key(part: Part, layer: u8, id: u32) -> u64 {
    (u64::from(part as u8) << 40) | (u64::from(layer) << 32) | u64::from(id)
}

/// One posed model at one tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Actor {
    pub key: u64,
    pub model: u32,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub color: Option<[f32; 3]>,
    pub opacity: f32,
    pub poses: Poses,
    /// Do not interpolate from the previous tick (a jump).
    pub snap: bool,
    /// Selection body: circle radius and pick height in metres (units and buildings).
    pub body: Option<[f32; 2]>,
    /// How much a building or unit works, 0 at rest to 1: its active emission (D65).
    pub activity: f32,
    /// A tower's turret yaw in model space (radians), when it has one.
    pub aim: Option<f32>,
}

impl Actor {
    pub(crate) fn new(key: u64, model: u32, position: Vec3, rotation: Quat, scale: Vec3) -> Self {
        Self {
            key,
            model,
            position,
            rotation,
            scale,
            color: None,
            opacity: 1.0,
            poses: Poses::default(),
            snap: false,
            body: None,
            activity: 0.0,
            aim: None,
        }
    }
}

/// Static trees hidden by the live scene, by their index in the static instance list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HiddenStatics {
    /// Advances when any bit changes.
    pub revision: u32,
    pub bits: Arc<Vec<u64>>,
}

impl HiddenStatics {
    pub fn get(&self, index: usize) -> bool {
        self.bits
            .get(index / 64)
            .is_some_and(|w| w & (1 << (index % 64)) != 0)
    }
}

/// Counts for logs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub units: u32,
    pub buildings: u32,
    pub corpses: u32,
    pub felling: u32,
    pub missiles: u32,
    pub shells: u32,
}

/// Everything the renderer draws of one tick's live scene.
#[derive(Debug, Clone, Default)]
pub struct Presentation {
    pub tick: u32,
    /// Model entries by index (append-only across ticks).
    pub models: Arc<Vec<String>>,
    /// Sorted by key.
    pub actors: Vec<Actor>,
    pub hidden: HiddenStatics,
    pub counts: Counts,
    /// The centre (x, z) of the largest fight: units swinging, by 16-cell neighbourhood.
    pub battle: Option<[f32; 2]>,
    /// Spell and combat effects playing at this tick.
    pub effects: EffectSnapshot,
    /// The viewer's fog of war (`None` for observers).
    pub fog: Option<canopy_sim::view::FogView>,
    /// Units and buildings the world UI may mark, by id.
    pub bodies: Vec<Body>,
    /// Goods that arrived in the viewer's stock in the last [`POP_TICKS`], oldest first.
    pub pops: Vec<Pop>,
    /// What units and buildings sound like this tick (D97).
    pub sounds: Vec<crate::sounds::SoundCue>,
    /// Bodies falling as ragdolls (D114), by actor key (sorted): their parts' poses.
    pub ragdolls: Vec<(u64, crate::ragdoll::RagdollPose)>,
}

impl Presentation {
    pub fn actor(&self, key: u64) -> Option<&Actor> {
        self.actors
            .binary_search_by_key(&key, |a| a.key)
            .ok()
            .map(|i| &self.actors[i])
    }
}

/// Ticks a floating text lives: it rises and fades over them.
pub const POP_TICKS: u32 = 48;

/// A floating text over the world: goods arriving in the viewer's own stock ("+N" where
/// they arrived), a deny's jeer, or a map script's text.
#[derive(Debug, Clone, PartialEq)]
pub struct Pop {
    /// Where the text starts (world metres).
    pub position: Vec3,
    pub text: String,
    /// Its colour (linear).
    pub color: [f32; 3],
    /// The presented tick it arrived on.
    pub tick: u32,
    /// Its size against a delivery's.
    pub size: f32,
}

/// A rally point (cells) of a producer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RallyMark {
    pub x: f32,
    pub z: f32,
    pub surface: u32,
    /// A unit or resource it follows.
    pub target: Option<u32>,
}

/// What the world UI shows of a unit or building at a tick (old `SettlementLayer`
/// overlays: vital bars, circles, rallies, the mine label, badges).
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    pub id: u32,
    /// Its model's key in `actors` (absent while a scaffold stands for it).
    pub key: u64,
    /// Where it stands at this tick.
    pub position: Vec3,
    pub building: bool,
    /// An item on the ground: picked and ringed, but no minimap dot.
    pub item: bool,
    pub hero: bool,
    pub relation: canopy_sim::teams::Relation,
    pub owner: Option<u8>,
    pub hp: Option<u32>,
    pub max_hp: u32,
    /// Known to its owner (and observers).
    pub mana: Option<u32>,
    pub max_mana: u32,
    /// Selection circle radius and pick height (metres).
    pub radius: f32,
    pub height: f32,
    pub remembered: bool,
    /// Fights the viewer's side unprompted.
    pub hostile: Option<bool>,
    /// Walking surface (0 the ground, `n` the deck `n − 1`).
    pub surface: u32,
    /// Workers gathering for a base, and how many it wants.
    pub workforce: Option<(u32, u32)>,
    pub rally: Option<RallyMark>,
    /// Icon assets of its item statuses.
    pub badges: Vec<String>,
    /// Construction or training progress, 0–1.
    pub progress: Option<f32>,
    /// A building still under construction.
    pub constructing: bool,
    /// Cast progress, 0–1 (a channel counts down).
    pub cast: Option<f32>,
    /// Its owner's attack order target.
    pub commanded: Option<u32>,
    /// Its model, scale and idle clip (index, seconds): the portrait.
    pub model: u32,
    pub scale: f32,
    pub idle: Option<(u16, f32)>,
    /// Its model's own close portrait framing (asset.json `display.portrait`).
    pub portrait: Option<canopy_render::PortraitFraming>,
    /// A building's footprint on the map (cells, turned by its rotation): the minimap.
    pub footprint: Option<[f32; 2]>,
    /// A deposit with something left to harvest.
    pub deposit: bool,
    /// The colour (linear) of the resource this building yields, as a deposit or standing
    /// on one (`placementOn`): the minimap draws it so.
    pub resource_color: Option<[f32; 3]>,
    /// A building that needs power stands outside its owner's network (D66).
    pub unpowered: bool,
    /// An enemy kept off the viewer's minimap (a `minimapHidden` status, D215).
    pub unmapped: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_order_by_part_then_id() {
        assert!(key(Part::Entity, 0, 9) < key(Part::Corpse, 0, 1));
        assert!(key(Part::Missile, 0, 5) < key(Part::Missile, 1, 5));
        assert_ne!(key(Part::Cargo, 0, 3), key(Part::Entity, 0, 3));
    }
}
