//! What the script API reads of other systems' state (orders, hero items, containment,
//! fallen heroes, health, perception and the casts a unit could make), behind one trait so
//! the API's tests can stand in for a system; and the turning maths of scripted facing.

use crate::{
    catalog::Catalog,
    combat::Senses,
    entity::{Entity, Milli},
    math,
    state::State,
};
use canopy_content::{Id, placement::Owner};

pub trait Systems {
    /// The unit is carrying out an order.
    fn has_order(&self, entity: &Entity) -> bool;
    /// Hero item slots; `None` for entities without an inventory.
    fn equipment(&self, entity: &Entity) -> Option<Vec<Option<Id>>>;
    /// Inside a garrison or containing ability, or being released from one.
    fn contained(&self, entity: &Entity) -> bool;
    /// A fallen hero awaiting revival.
    fn fallen(&self, entity: &Entity) -> bool;
    /// Maximum health with levels, bonuses and upgrades applied.
    fn max_hp(&self, catalog: &Catalog, entity: &Entity) -> u32;
    /// The world's perception and combat rules; `None` where a run has no world beside it
    /// (tools, tests): then every owner sees everything and no weapon's damage is known.
    fn senses(&self) -> Option<Senses<'_>> {
        None
    }
    /// The casts `caster` could make now ([`crate::mission::api::casts`]); none without a
    /// world beside the run.
    fn casts(&self, _state: &State, _caster: &Entity, _heroes: f64) -> Vec<Cast> {
        Vec::new()
    }
}

/// One cast a unit could make: its binding at the aim its declared AI scores best among
/// what its owner sees, and how much good that does.
#[derive(Debug, Clone, PartialEq)]
pub struct Cast {
    pub binding: String,
    pub ability: Id,
    /// The item whose use it is.
    pub item: Option<Id>,
    /// The hero level its first rank needs (0: none).
    pub unlock: u32,
    pub cost: u32,
    /// Seconds until it has cooled down.
    pub cooldown: f64,
    /// Cooled down and paid for.
    pub ready: bool,
    /// Whom its declared AI favours (`AiPreference`), and its declared intent.
    pub preference: &'static str,
    pub intent: Option<&'static str>,
    /// A toggle that is on.
    pub raised: bool,
    /// Where it would go: a unit, else a point (cells); none when it is not ready or
    /// nothing is worth it.
    pub target: Option<crate::entity::EntityId>,
    pub at: Option<(f64, f64)>,
    pub score: f64,
    /// The score of the same aim counting only what happens to heroes.
    pub hero_score: f64,
}

/// Whether `owner` sees `entity` now (an owner's own always), as its view shows it.
pub fn sees(systems: &dyn Systems, state: &State, owner: Owner, entity: &Entity) -> bool {
    systems
        .senses()
        .is_none_or(|s| s.sight(state).seen(owner, entity))
}

/// The systems read from the state alone: every one but hero items, which need the
/// catalog ([`Live`]).
pub struct Current;

impl Systems for Current {
    fn has_order(&self, entity: &Entity) -> bool {
        entity.unit.as_ref().is_some_and(|u| u.order.is_some())
    }

    fn equipment(&self, _: &Entity) -> Option<Vec<Option<Id>>> {
        None
    }

    fn contained(&self, entity: &Entity) -> bool {
        entity
            .unit
            .as_ref()
            .is_some_and(|u| u.contained.is_some() || u.release.is_some())
    }

    fn fallen(&self, entity: &Entity) -> bool {
        crate::heroes::fallen(entity)
    }

    fn max_hp(&self, catalog: &Catalog, entity: &Entity) -> u32 {
        crate::stats::max_hp(catalog, entity)
    }
}

/// The systems of the full simulation: hero item slots come from `items`; perception and
/// the ability scorer from the abilities' context, when the run has one.
pub struct Live<'s, 'w> {
    pub catalog: &'s Catalog,
    pub spells: Option<&'s crate::abilities::Ctx<'w>>,
}

impl Systems for Live<'_, '_> {
    fn has_order(&self, entity: &Entity) -> bool {
        Current.has_order(entity)
    }

    fn equipment(&self, entity: &Entity) -> Option<Vec<Option<Id>>> {
        let slots = crate::items::slots(self.catalog, entity)?;
        Some(
            slots
                .into_iter()
                .map(|s| s.map(|d| self.catalog.id(d).clone()))
                .collect(),
        )
    }

    fn contained(&self, entity: &Entity) -> bool {
        Current.contained(entity)
    }

    fn fallen(&self, entity: &Entity) -> bool {
        Current.fallen(entity)
    }

    fn max_hp(&self, catalog: &Catalog, entity: &Entity) -> u32 {
        Current.max_hp(catalog, entity)
    }

    fn senses(&self) -> Option<Senses<'_>> {
        self.spells.map(|c| c.senses)
    }

    fn casts(&self, state: &State, caster: &Entity, heroes: f64) -> Vec<Cast> {
        self.spells.map_or_else(Vec::new, |ctx| {
            super::api::casts::of(ctx, state, caster, heroes)
        })
    }
}

/// Degrees per second when a definition does not say.
pub const DEFAULT_TURN_RATE: u32 = 720;

/// Turns `entity` one tick toward `target` at `turn_rate` degrees per second. True once it
/// faces the target (within a degree beyond the last step).
pub fn turn_toward(entity: &mut Entity, target: Milli, turn_rate: u32) -> bool {
    let rate = i64::from(turn_rate) * 1000 / i64::from(crate::mission::TICKS_PER_SECOND);
    let rotation = i64::from(entity.rotation);
    let difference = turn_difference(rotation, heading(entity.position, rotation, target));
    entity.rotation = (rotation + difference.clamp(-rate, rate)).rem_euclid(FULL_TURN) as i32;
    difference.abs() <= rate + 1000
}

/// Millidegrees in a turn.
const FULL_TURN: i64 = 360_000;

/// World yaw toward `to` in millidegrees (+y forward, clockwise); `rotation` when already
/// there.
pub(super) fn heading(from: Milli, rotation: i64, to: Milli) -> i64 {
    let dx = f64::from(to.x - from.x) / 1000.0;
    let dy = f64::from(to.y - from.y) / 1000.0;
    if dx * dx + dy * dy < 1e-10 {
        return rotation;
    }
    let degrees = (math::atan2(dx, dy).to_degrees() + 360.0) % 360.0;
    ((degrees * 1000.0).round() as i64).rem_euclid(FULL_TURN)
}

/// The shortest signed turn from `from` to `to`; a half turn goes clockwise.
fn turn_difference(from: i64, to: i64) -> i64 {
    let difference = (to - from).rem_euclid(FULL_TURN);
    if difference > FULL_TURN / 2 {
        difference - FULL_TURN
    } else {
        difference
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_follow_the_world_yaw() {
        let origin = Milli { x: 0, y: 0 };
        assert_eq!(heading(origin, 5, Milli { x: 0, y: 1000 }), 0);
        assert_eq!(heading(origin, 5, Milli { x: 1000, y: 0 }), 90_000);
        assert_eq!(heading(origin, 5, Milli { x: 0, y: -1000 }), 180_000);
        assert_eq!(heading(origin, 5, Milli { x: -1000, y: 0 }), 270_000);
        assert_eq!(heading(origin, 5, origin), 5);
        assert_eq!(turn_difference(350_000, 10_000), 20_000);
        assert_eq!(turn_difference(10_000, 350_000), -20_000);
        assert_eq!(turn_difference(0, 180_000), 180_000);
    }
}
