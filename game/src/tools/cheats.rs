//! The developer tools' edits of a match's state, to set up what a picture should show: a
//! unit or building that dies on the next tick, a building at some health, stock, a hero's
//! experience or its fall. Never part of a played match: they write the state directly.

use canopy_content::{Id, placement::Owner};
use canopy_sim::{World, entity::EntityId};

/// `targets` die on the next tick (a scripted hit on a single point of health), so their
/// deaths play as in a match.
pub fn kill(world: &mut World, targets: impl IntoIterator<Item = EntityId>) {
    let state = world.state_mut();
    for target in targets {
        state.combat.scripted.push(canopy_sim::combat::ScriptedHit {
            target,
            source: None,
            amount: 1,
        });
        if let Some(e) = state.entities.get_mut(target) {
            e.hp = Some(1);
        }
    }
}

/// `target` at `share` (0–1) of `max_hp`, never below one point.
pub fn set_health(world: &mut World, target: EntityId, max_hp: u32, share: f32) {
    if let Some(e) = world.state_mut().entities.get_mut(target) {
        e.hp = Some(((max_hp as f32 * share).round() as u32).max(1));
    }
}

/// `owner` holds `amount` of `item`.
pub fn fund(world: &mut World, owner: Owner, item: Id, amount: u32) {
    world
        .state_mut()
        .wallets
        .entry(owner)
        .or_default()
        .insert(item, amount);
}

/// `hero` gains `amount` experience (its level follows on the next tick).
pub fn grant_experience(world: &mut World, hero: EntityId, amount: u32) {
    if let Some(p) = world
        .state_mut()
        .entities
        .get_mut(hero)
        .and_then(|e| e.progression.as_mut())
    {
        p.experience += amount;
    }
}

/// `hero` falls, as when it dies: kept to be revived.
pub fn fell_hero(world: &mut World, hero: EntityId) {
    if let Some(e) = world.state_mut().entities.get_mut(hero) {
        canopy_sim::heroes::retain(e);
    }
}
