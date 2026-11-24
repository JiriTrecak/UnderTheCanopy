//! What vision asks of the entities it watches (old observation's concealment, detection,
//! form and containment-sight rules): how far each sees and from how high, whether it is
//! blind inside a holder, concealed, detecting, or lending its sight. The answers come
//! from definitions, garrisons and the abilities' forms and statuses; vision picks them up
//! on its next pass without further calls.

use crate::{catalog::Catalog, entity::Entity};
use canopy_content::placement::Owner;

/// Sight radius in cells; 0 for entities that see nothing.
pub fn radius(catalog: &Catalog, entity: &Entity) -> u32 {
    catalog.get(entity.definition).vision.unwrap_or(0)
}

/// Height of the body above its floor in centimetres when it flies (its form's
/// locomotion), `None` on the ground.
pub fn flight_cm(catalog: &Catalog, entity: &Entity) -> Option<i32> {
    crate::abilities::forms::flight_cm(catalog, entity)
}

/// Extra eye height in centimetres: a garrisoned lookout's floor.
pub fn lift_cm(entity: &Entity) -> i32 {
    crate::garrisons::lift_cm(entity)
}

/// The entity gives no sight and takes part in no sight test: inside a garrison or a
/// containing ability, or waiting to be released from one. A lookout's archer still sees
/// (from its height).
pub fn blind(entity: &Entity) -> bool {
    entity
        .unit
        .as_ref()
        .is_some_and(|u| u.contained.is_some() || u.release.is_some())
}

/// Concealed by a status: observers outside its team also need detection.
pub fn hidden(catalog: &Catalog, entity: &Entity, tick: u32) -> bool {
    !entity.statuses.is_empty() && crate::abilities::statuses::hidden(catalog, entity, tick)
}

/// Radius in cells within which the entity reveals concealed units.
pub fn detection(catalog: &Catalog, entity: &Entity, tick: u32) -> u32 {
    if entity.statuses.is_empty() {
        return 0;
    }
    crate::abilities::statuses::detection(catalog, entity, tick)
}

/// Owners that borrow this sensor's ordinary sight, such as the owner of a unit it
/// contains with `shareVision`. Ownership, control and detection stay separate.
pub fn lends_sight(entity: &Entity, mut lend: impl FnMut(Owner)) {
    if let Some(l) = &entity.links {
        for &owner in &l.lent_sight {
            lend(owner);
        }
    }
}
