//! Combat (old `combat.ts`, `attackApproach.ts`, `attackPositions.ts`, `targetIndex.ts`,
//! `combatIntent.ts`, `charge.ts`, `attackTiming.ts`, `damage.ts`, `missiles.ts`,
//! `shellCombat.ts` and the death handling of `game.ts`).
//!
//! **Planning** (step 5, [`plan::plan`]): every ready unit on the map, in id order,
//! advances its weapon timeline, keeps or drops its target, acquires the nearest hostile
//! one (staggered: a unit looks around on ticks where `tick % 8 == id % 8`), approaches a
//! firing or striking position, starts a charge, or carries out its move, patrol, follow
//! or hold order. Neutral camp members return home past their leash.
//!
//! **Resolution** (step 7, [`resolve::resolve`]): shells, then missiles land; then every
//! unit whose swing reaches its impact tick strikes, launches a missile or lobs a shell.
//! Damage is summed per target and applied in id order, so every hit of a tick lands
//! simultaneously; then deaths ([`deaths`]) and experience ([`crate::heroes`]).
//!
//! Engine-level content ids are contracts checked when the world starts ([`rules`]).

pub mod approach;
pub mod charge;
pub mod damage;
pub mod deaths;
pub mod plan;
pub mod projectiles;
pub mod resolve;
pub mod rules;
pub mod senses;
pub mod targets;
pub mod view;

pub use projectiles::{Missile, Shell};
pub use rules::Rules;
pub use senses::Senses;
pub use view::{Battle, CombatView};

use crate::entity::{EntityId, Place};
use canopy_content::placement::Owner;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

/// Units look for targets on ticks where `tick % STAGGER == id % STAGGER`.
pub const STAGGER: u32 = 8;
/// Ticks between attack approach replans.
pub const APPROACH_RETRY_TICKS: u32 = 6;

/// A swing in progress: wind-up until `impact`, recovery until `ends`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attack {
    pub target: EntityId,
    /// The attack cycle captured when the swing began.
    pub cycle_ticks: u32,
    pub started: u32,
    pub impact: u32,
    pub ends: u32,
    /// The blow landed or the shot left.
    pub released: bool,
    /// The form combat profile it was begun with, when not the unit's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<crate::catalog::Def>,
}

/// Where a target was last seen, so a unit can search for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pursuit {
    pub target: EntityId,
    /// The cell it stood on.
    pub position: Place,
    pub seen_tick: u32,
}

/// A charge: faster movement and a harder first blow against one target.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Charge {
    /// `None` once the charge ended; the cooldown stays.
    pub target: Option<EntityId>,
    pub expires: u32,
    /// No new charge before this tick.
    pub ready_tick: u32,
    /// Movement speed while charging, permille.
    pub speed_permille: u32,
    /// The form combat profile it was begun with, when not the unit's own.
    pub profile: Option<crate::catalog::Def>,
}

/// A movement slow from a shell splash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Slow {
    pub permille: u32,
    pub expires: u32,
}

/// A unit's combat state.
#[skip_serializing_none]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitCombat {
    /// Ticks until the weapon may swing again.
    #[serde(default)]
    pub cooldown: u32,
    pub attack: Option<Attack>,
    pub pursuit: Option<Pursuit>,
    pub charge: Option<Charge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slows: Vec<Slow>,
}

impl UnitCombat {
    /// Nothing to save.
    pub fn is_idle(&self) -> bool {
        *self == Self::default()
    }

    /// The strongest slow still running.
    pub fn slow(&self) -> u32 {
        self.slows.iter().map(|s| s.permille).max().unwrap_or(0)
    }
}

/// A body left by a dead unit, for abilities that raise or consume corpses.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Corpse {
    pub id: EntityId,
    pub definition: crate::catalog::Def,
    pub owner: Owner,
    /// The cell it lies on.
    pub position: Place,
    pub rotation: i32,
    pub died: u32,
    pub expires: u32,
    pub camp: Option<String>,
    pub progression: Option<crate::heroes::Progression>,
    /// Learned ranks, cooldowns and autocast, kept for resurrection (no mana, no cast).
    pub caster: Option<Box<crate::abilities::Caster>>,
}

/// Damage a mission script dealt, applied by the next combat resolution.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptedHit {
    pub target: EntityId,
    pub source: Option<EntityId>,
    pub amount: u32,
}

/// Saved combat state outside entities.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CombatState {
    /// Homing missiles in flight (and landed ones for a few ticks, for views), by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missiles: Vec<Missile>,
    /// Shells in flight (and landed ones for a while, for views), by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shells: Vec<Shell>,
    /// Corpses by death tick, then id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corpses: Vec<Corpse>,
    /// Mission damage waiting for the next resolution, in call order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scripted: Vec<ScriptedHit>,
}

/// How far past its range a begun swing still reaches a target that can move (cells):
/// Dota's attack range buffer, 250 of its units (StarCraft II's range slop does the same).
/// A target that walks out of it before the blow calls the swing off.
pub const ATTACK_RANGE_BUFFER: f64 = 3.5;

/// How far (cells, past body edges) a weapon of `range` reaches `target` from where
/// `attacker` stands. A unit is reached at the range. A building is reached from the cells
/// beside it, however short the weapon: bodies stop on cell centres, which stand half a
/// cell and whole cells past a footprint's edges, so the nearest one a body fits on can
/// leave more free space than a melee weapon spans (at half size, D183, a medium body stops
/// three quarters of a cell off, its blade spans 0.4). Every reach test of the fight uses
/// this, so the spot an attacker walks to is one it strikes from.
pub fn reach(
    spatial: &crate::spatial::Spatial,
    range: f64,
    attacker: &crate::entity::Entity,
    target: &crate::entity::Entity,
) -> f64 {
    if target.unit.is_some() {
        return range;
    }
    range.max(beside(spatial.body_of(attacker).radius))
}

/// The free space between a footprint and a body of `radius` on the nearest cell centre
/// past its edge that the body fits on: centres lie at 0.5, 1.5, … cells, and the body's
/// square must stay short of the edge.
fn beside(radius: f64) -> f64 {
    (radius + 0.5).floor() + 0.5 - radius
}

/// How far (cells, past body edges) a begun swing of `weapon` reaches `target`: its
/// [`reach`] and [`ATTACK_RANGE_BUFFER`], or for a target that cannot move (a building)
/// only the weapon's own buffer.
pub fn swing_reach(
    catalog: &crate::catalog::Catalog,
    spatial: &crate::spatial::Spatial,
    weapon: &rules::Weapon,
    attacker: &crate::entity::Entity,
    target: &crate::entity::Entity,
) -> f64 {
    let moves =
        target.unit.is_some() && catalog.get(target.definition).behaviors.movement.is_some();
    let buffer = if moves {
        ATTACK_RANGE_BUFFER.max(weapon.range_buffer)
    } else {
        weapon.range_buffer
    };
    reach(spatial, weapon.range, attacker, target) + buffer
}

/// Whether `b`, a unit of `a`'s own side, is still too healthy for `a` to attack: the
/// rules' denies (D221) let a friendly unit be attacked only below a share of its health.
/// False for foes and when the rules have no denies.
pub fn deny_blocked(
    catalog: &crate::catalog::Catalog,
    state: &crate::state::State,
    hostile: bool,
    b: &crate::entity::Entity,
) -> bool {
    let Some(deny) = catalog.content.rules.experience.deny.as_ref() else {
        return false;
    };
    if hostile {
        return false;
    }
    let Some(hp) = b.hp else {
        return false;
    };
    let most =
        crate::stats::Stats::pools(catalog, b, crate::stats::research(state, b.owner)).max_hp;
    u64::from(hp) * 1000 >= u64::from(most) * u64::from(deny.below_permille)
}

/// Content ticks (25 ms each, `AUTHORED_TICK_MS`) in simulation ticks.
pub fn ticks(authored: u32) -> u32 {
    authored * canopy_content::game::AUTHORED_TICK_MS / (1000 / crate::mission::TICKS_PER_SECOND)
}

/// Movement speed factors of a unit, permille each (old movement budget): its stats'
/// move speed (slows, items) and its charge.
pub fn speed_factors(
    catalog: &crate::catalog::Catalog,
    research: &[canopy_content::Id],
    e: &crate::entity::Entity,
    tick: u32,
) -> (u32, u32) {
    let charge = match e.unit.as_ref().and_then(|u| u.combat.charge.as_ref()) {
        Some(c) if charge::charging(e, tick) => c.speed_permille,
        _ => 1000,
    };
    (
        crate::stats::move_speed_permille(catalog, e, research),
        charge,
    )
}

/// Combat's derived side, rebuilt from content, map and setup (never saved).
#[derive(Debug)]
pub struct Runtime {
    pub rules: Rules,
    pub camps: crate::camps::Camps,
    pub scratch: plan::Scratch,
}

impl Runtime {
    pub fn new(
        catalog: &crate::catalog::Catalog,
        map: &canopy_content::map::UtcMap,
    ) -> Result<Self, String> {
        Ok(Self {
            rules: Rules::new(catalog)?,
            camps: crate::camps::Camps::new(map),
            scratch: plan::Scratch::default(),
        })
    }
}
