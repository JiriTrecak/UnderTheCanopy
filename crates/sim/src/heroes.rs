//! Experience and heroes (old `progression.ts`, `heroRoster.ts`, the hero half of
//! `Revival.retain`).
//!
//! One reward pool per combat death goes to the killer's team: units with levels near the
//! victim share it (by id, remainders to the lowest ids), else, when the rules allow it,
//! every eligible unit of the killer anywhere. Neutral kills pay less per level and stop
//! paying at a level cap; a lone hero earns a bonus that grows with roster capacity.
//!
//! Dead heroes are kept as **fallen** entities with their identity and experience, so
//! revival ([`crate::economy::revival`]) brings the same hero back.

use crate::{
    catalog::Catalog,
    entity::{Entity, EntityId, Unit},
    state::{FactKind, State},
    stats::Stats,
    teams::Teams,
};
use canopy_content::{Id, game::Definition, placement::Owner};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progression {
    pub experience: u32,
}

/// The progression a new entity of `definition` starts with.
pub fn initial(definition: &Definition, experience: Option<u32>) -> Option<Progression> {
    definition
        .behaviors
        .progression
        .as_ref()
        .map(|_| Progression {
            experience: experience.unwrap_or(0),
        })
}

/// Keeps a dead hero as a fallen entity (old `Revival.retain`): no health, a fresh unit,
/// nothing carried. It stays in the entity table with its id and experience but takes part
/// in nothing until revived.
pub fn retain(e: &mut Entity) {
    // It lies on the cell it fell on (old units dropped their sub-cell position).
    let (x, y) = e.position.cell();
    e.position = crate::entity::Milli {
        x: x * crate::entity::Milli::CELL,
        y: y * crate::entity::Milli::CELL,
    };
    e.hp = Some(0);
    e.fallen = true;
    e.unit = Some(Box::<Unit>::default());
    e.inventory.clear();
}

/// The heroes an owner has (alive, fallen or in training) and how many distinct heroes its
/// halls allow (old `heroRoster`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roster {
    pub capacity: u32,
    pub definitions: Vec<Id>,
}

impl Roster {
    pub fn of(state: &State, catalog: &Catalog, owner: Owner) -> Self {
        let mut roster = Self::default();
        for e in state.entities.iter().filter(|e| e.owner == owner) {
            let d = catalog.get(e.definition);
            if e.unit.is_some() || d.kind == canopy_content::game::Kind::Building {
                if d.is_hero()
                    && !crate::abilities::actor::summoned(e)
                    && !roster.definitions.contains(&d.id)
                {
                    roster.definitions.push(d.id.clone());
                }
                if e.hp.is_some_and(|hp| hp == 0) {
                    continue;
                }
                if e.construction.is_none() {
                    roster.capacity = roster.capacity.max(d.hero_capacity.unwrap_or(0));
                }
                // Paid recruits hold their place.
                for q in e.production.iter().flat_map(|p| &p.queue) {
                    let queued = catalog.get(q.definition);
                    if queued.is_hero() && !roster.definitions.contains(&queued.id) {
                        roster.definitions.push(queued.id.clone());
                    }
                }
            }
        }
        roster
    }

    pub fn used(&self) -> usize {
        self.definitions.len()
    }
}

/// Pays experience for `dead`, killed by a hit credited to `owner` (old
/// `Progression.award`). The caller checked that the kill was hostile.
pub fn award(state: &mut State, catalog: &Catalog, teams: &Teams, dead: EntityId, owner: Owner) {
    award_share(state, catalog, teams, dead, owner, false, 1000);
}

/// Pays the foes of `dead`'s owner near it `permille` of its experience: it was denied
/// (killed by its own side, D221).
pub fn award_denied(
    state: &mut State,
    catalog: &Catalog,
    teams: &Teams,
    dead: EntityId,
    permille: u32,
) {
    let Some(owner) = state.entities.get(dead).map(|e| e.owner) else {
        return;
    };
    award_share(state, catalog, teams, dead, owner, true, permille);
}

/// Pays `permille` of `dead`'s experience to the heroes allied with `owner`, or with
/// `foes` to the heroes hostile to `owner`.
#[allow(clippy::too_many_arguments)]
fn award_share(
    state: &mut State,
    catalog: &Catalog,
    teams: &Teams,
    dead: EntityId,
    owner: Owner,
    foes: bool,
    permille: u32,
) {
    if owner == Owner::Nobody || permille == 0 {
        return;
    }
    let Some(victim) = state.entities.get(dead) else {
        return;
    };
    let definition = catalog.get(victim.definition);
    if definition.kind != canopy_content::game::Kind::Unit {
        return;
    }
    let policy = &catalog.content.rules.experience;
    let table = if definition.is_hero() {
        &policy.hero_rewards
    } else {
        &policy.unit_rewards
    };
    let level = Stats::of(catalog, victim, crate::stats::research(state, victim.owner)).level;
    let base = definition.experience_yield.unwrap_or_else(|| {
        let index = (level as usize).min(table.len()).saturating_sub(1);
        table.get(index).copied().unwrap_or(0)
    });
    // Summoned victims pay less; a script's rate scales it all (a Turbo mode).
    let reward = if crate::abilities::actor::summoned(victim) {
        base * policy.summon_multiplier_permille / 1000
    } else {
        base
    };
    let reward = (u64::from(reward) * u64::from(state.reward_rates.experience_permille) / 1000
        * u64::from(permille)
        / 1000) as u32;
    if reward == 0 {
        return;
    }
    let neutral = victim.owner == Owner::Nobody;
    let (vx, vy) = (i64::from(victim.position.x), i64::from(victim.position.y));
    let level_cap = level_cap(state);
    let ceiling = |e: &Entity| {
        let levels = &catalog
            .get(e.definition)
            .behaviors
            .progression
            .as_ref()
            .expect("progression")
            .levels;
        let mut top = levels.len();
        if let Some(cap) = level_cap {
            top = top.min(cap as usize);
        }
        if neutral {
            top = top.min(policy.neutral_level_cap as usize);
        }
        levels[top.max(1) - 1].experience
    };
    let tick = state.tick;
    let eligible = |e: &Entity| {
        e.hp.is_some_and(|hp| hp > 0)
            && e.ready_tick <= tick
            && e.unit
                .as_ref()
                .is_some_and(|u| u.contained.is_none() && u.release.is_none())
            && e.progression
                .as_ref()
                .is_some_and(|p| p.experience < ceiling(e))
            && e.owner != Owner::Nobody
            && !crate::abilities::actor::summoned(e)
            && if foes {
                !teams.allied(e.owner, owner)
            } else {
                teams.allied(e.owner, owner)
            }
    };
    let candidates: Vec<EntityId> = state
        .entities
        .iter()
        .filter(|e| eligible(e))
        .map(|e| e.id)
        .collect();
    let nearby: Vec<EntityId> = candidates
        .iter()
        .copied()
        .filter(|&id| {
            let e = state.entities.get(id).expect("candidate");
            let radius = i64::from(
                catalog
                    .get(e.definition)
                    .behaviors
                    .progression
                    .as_ref()
                    .expect("progression")
                    .experience_radius,
            ) * 1000;
            let (dx, dy) = (i64::from(e.position.x) - vx, i64::from(e.position.y) - vy);
            dx * dx + dy * dy <= radius * radius
        })
        .collect();
    let heroes = if !nearby.is_empty() {
        nearby
    } else if policy.global_fallback && !foes {
        candidates
            .into_iter()
            .filter(|&id| state.entities.get(id).is_some_and(|e| e.owner == owner))
            .collect()
    } else {
        Vec::new()
    };
    // A lone hero's bonus, by owner: experience changes no roster, so once per award.
    let mut solo: BTreeMap<Owner, u32> = BTreeMap::new();
    for &id in &heroes {
        let owner = state.entities.get(id).expect("hero").owner;
        solo.entry(owner).or_insert_with(|| {
            let roster = Roster::of(state, catalog, owner);
            if roster.used() != 1 {
                return 0;
            }
            let bonuses = &policy.solo_hero_tier_bonus_permille;
            (roster.capacity as usize)
                .min(bonuses.len())
                .checked_sub(1)
                .and_then(|i| bonuses.get(i))
                .copied()
                .unwrap_or(0)
        });
    }
    let count = heroes.len() as u32;
    for (i, id) in heroes.into_iter().enumerate() {
        let e = state.entities.get(id).expect("hero");
        let research = crate::stats::research(state, e.owner);
        let before = Stats::of(catalog, e, research);
        let share = reward / count + u32::from((i as u32) < reward % count);
        let bonus = solo[&e.owner];
        let multiplier = if neutral {
            (before.level as usize)
                .checked_sub(1)
                .and_then(|i| policy.neutral_multipliers_permille.get(i))
                .copied()
                .unwrap_or(0)
        } else {
            1000
        };
        let amount =
            u64::from(share) * u64::from(multiplier) * (1000 + u64::from(bonus)) / 1_000_000;
        let cap = ceiling(e);
        gain(state, catalog, id, amount, cap);
    }
}

/// Adds `amount` experience to a hero, up to `cap`: its health and mana grow with its
/// levels (damage and mana spent stay spent), and a level reached is told to its player
/// and to the map script (`HeroLeveled`).
pub fn gain(state: &mut State, catalog: &Catalog, id: EntityId, amount: u64, cap: u32) {
    let Some(e) = state.entities.get(id).filter(|e| e.progression.is_some()) else {
        return;
    };
    let owner = e.owner;
    let before = Stats::of(catalog, e, crate::stats::research(state, owner));
    let name = canopy_content::text::name(&catalog.get(e.definition).id);
    let e = state.entities.get_mut(id).expect("hero");
    let progression = e.progression.as_mut().expect("progression");
    progression.experience = (u64::from(progression.experience) + amount)
        .min(u64::from(cap.max(progression.experience))) as u32;
    let after = {
        let e = state.entities.get(id).expect("hero");
        Stats::of(catalog, e, crate::stats::research(state, owner))
    };
    let e = state.entities.get_mut(id).expect("hero");
    if let Some(hp) = &mut e.hp {
        *hp = (i64::from(*hp) + i64::from(after.max_hp) - i64::from(before.max_hp)).max(0) as u32;
    }
    if let Some(c) = &mut e.caster {
        c.mana = (i64::from(c.mana) + i64::from(after.max_mana) - i64::from(before.max_mana)).max(0)
            as u32;
    }
    if after.level > before.level {
        state.fact(
            owner,
            FactKind::Command,
            crate::msg!(
                "message.reached-level",
                name = name.clone(),
                level = after.level
            ),
        );
        crate::mission::record_level(state, catalog, id, after.level);
    }
}

/// The most experience a hero may reach: its last level's, or the campaign's level cap.
pub fn experience_cap(state: &State, catalog: &Catalog, e: &Entity) -> u32 {
    let Some(progression) = catalog.get(e.definition).behaviors.progression.as_ref() else {
        return 0;
    };
    let levels = &progression.levels;
    let mut top = levels.len();
    if let Some(cap) = level_cap(state) {
        top = top.min(cap as usize);
    }
    levels.get(top.max(1) - 1).map_or(0, |l| l.experience)
}

/// The campaign's hero level cap, if it sets one.
pub fn level_cap(state: &State) -> Option<u32> {
    state.campaign.as_ref().and_then(|c| c.hero_level_cap)
}
