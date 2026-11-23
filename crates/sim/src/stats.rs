//! Resolved unit statistics (old `stats.ts`): the definition (or its form's combat profile),
//! its level from experience, permanent bonuses, equipment, research, then the modifiers of
//! statuses and items and a map script's bonuses. One path for simulation, views and AI.

use crate::{catalog::Catalog, entity::Entity, state::State};
use canopy_content::{Id, placement::Owner};

/// Slowest and fastest movement, permille of the authored speed.
pub const MOVE_SPEED_RANGE: (u32, u32) = (200, 1800);
/// Caps of the combined modifiers.
pub const MAX_COOLDOWN_REDUCTION: i64 = 400;
pub const MAX_LIFESTEAL: i64 = 400;
pub const MAX_MELEE_REFLECTION: i64 = 1000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    /// 1-based.
    pub level: u32,
    pub max_hp: u32,
    /// Weapon damage in thousandths (research percentages stay exact).
    pub damage_milli: u64,
    pub armor: i32,
    pub cooldown_ticks: u32,
    pub max_mana: u32,
    pub move_speed_permille: u32,
    pub cooldown_reduction_permille: u32,
    pub lifesteal_permille: u32,
    pub melee_reflection_permille: u32,
    /// Of damage dealt other than by attacks (D209).
    pub spell_lifesteal_permille: u32,
    /// Points per second.
    pub health_regen: f64,
    pub mana_regen: f64,
}

/// The pools of [`Stats`] ([`Stats::pools`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pools {
    pub max_hp: u32,
    pub max_mana: u32,
    /// Points per second.
    pub health_regen: f64,
    pub mana_regen: f64,
}

/// An owner's completed research (sorted, as the old game kept it).
pub fn research(state: &State, owner: Owner) -> &[Id] {
    state.economy.researched(owner)
}

impl Stats {
    /// The entity's statistics with `research` (its owner's) applied.
    pub fn of(catalog: &Catalog, e: &Entity, research: &[Id]) -> Self {
        Self::of_with(
            catalog,
            e,
            research,
            crate::abilities::statuses::control_immunities(catalog, e),
        )
    }

    /// [`Stats::of`] with the entity's control immunities already known.
    pub fn of_with(catalog: &Catalog, e: &Entity, research: &[Id], immune: u8) -> Self {
        // A form's combat profile supplies the weapon (old `formDefinition`).
        let profile = crate::abilities::forms::weapon_def(catalog, e);
        Self::of_profile(catalog, e, research, immune, profile)
    }

    /// [`Stats::of_with`] with the weapon's profile ([`crate::abilities::forms::weapon_def`])
    /// already known.
    pub fn of_profile(
        catalog: &Catalog,
        e: &Entity,
        research: &[Id],
        immune: u8,
        profile: crate::catalog::Def,
    ) -> Self {
        let d = catalog.get(e.definition);
        let (level, row) = level_row(d, e);
        let combat = catalog.get(profile).behaviors.combat.as_ref();
        let mut max_hp =
            i64::from(row.map_or(d.body.as_ref().map_or(0, |b| b.max_hp), |l| l.max_hp));
        let mut damage = i64::from(row.map_or(combat.map_or(0, |c| c.damage), |l| l.damage));
        let mut armor = i64::from(row.map_or(d.body.as_ref().map_or(0, |b| b.armor), |l| l.armor));
        let cooldown = crate::combat::ticks(
            row.map_or(combat.map_or(1, |c| c.cooldown_ticks), |l| l.cooldown_ticks),
        );
        let mut max_mana = i64::from(row.map_or(
            d.behaviors.abilities.as_ref().map_or(0, |a| a.max_mana),
            |l| l.max_mana,
        ));
        let mut health_regen = row.map_or(0.0, |l| l.health_regen_per_second);
        let mut mana_regen = row.map_or(
            d.behaviors
                .abilities
                .as_ref()
                .map_or(0.0, |a| a.mana_regen_per_second),
            |l| l.mana_regen_per_second,
        );
        let (bonus_hp, bonus_damage, bonus_armor, bonus_mana) =
            crate::items::flat_stats(catalog, e);
        max_hp += bonus_hp;
        damage += bonus_damage;
        armor += bonus_armor;
        max_mana += bonus_mana;
        let mut damage_bonus: i64 = 0;
        let mut attack_speed: i64 = 1000;
        let mut move_speed: i64 = 1000;
        for id in research {
            let Some(r) = catalog.content.rules.research.get(id) else {
                continue;
            };
            for effect in r.effects.iter().filter(|e| e.units.contains(&d.id)) {
                max_hp += i64::from(effect.max_hp.unwrap_or(0));
                armor += i64::from(effect.armor.unwrap_or(0));
                damage_bonus += i64::from(effect.damage_permille.unwrap_or(0));
                attack_speed += i64::from(effect.attack_speed_permille.unwrap_or(0));
                move_speed += i64::from(effect.move_speed_permille.unwrap_or(0));
            }
        }
        let mut cooldown_reduction: i64 = 0;
        let mut lifesteal: i64 = 0;
        let mut reflection: i64 = 0;
        let mut spell_lifesteal: i64 = 0;
        if !e.statuses.is_empty() || e.equipment.is_some() || e.scripted.is_some() {
            use crate::abilities::library::control;
            let (immune_move, immune_attack) = (
                immune & control::MOVE_SLOW != 0,
                immune & control::ATTACK_SLOW != 0,
            );
            let mut add = |m: &crate::abilities::library::Modifiers| {
                max_hp += m.max_hp;
                max_mana += m.max_mana;
                damage += m.damage;
                armor += m.armor;
                health_regen += m.health_regen;
                mana_regen += m.mana_regen;
                move_speed += if immune_move {
                    m.move_speed_permille.max(0)
                } else {
                    m.move_speed_permille
                };
                cooldown_reduction += m.cooldown_reduction_permille;
                lifesteal += m.lifesteal_permille;
                reflection += m.melee_reflection_permille;
                spell_lifesteal += m.spell_lifesteal_permille;
                attack_speed += if immune_attack {
                    m.attack_speed_permille.max(0)
                } else {
                    m.attack_speed_permille
                };
                damage_bonus += m.damage_permille;
            };
            // Every modifier in the old order (`statuses::for_each_modifier`).
            crate::abilities::statuses::spell_modifiers_with(catalog, e, immune, &mut add);
            crate::items::non_spell_modifiers(catalog, e, &mut add);
            script_modifiers(e, &mut add);
        }
        Self {
            level,
            max_hp: max_hp.clamp(0, i64::from(u32::MAX)) as u32,
            damage_milli: (damage * (1000 + damage_bonus).max(0)).max(0) as u64,
            armor: armor.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            cooldown_ticks: (crate::combat::round_ratio(
                u64::from(cooldown),
                1000,
                attack_speed.max(200) as u64,
            ) as u32)
                .max(1),
            max_mana: max_mana.clamp(0, i64::from(u32::MAX)) as u32,
            move_speed_permille: slowed(e, immune, move_speed),
            cooldown_reduction_permille: cooldown_reduction.clamp(0, MAX_COOLDOWN_REDUCTION) as u32,
            lifesteal_permille: lifesteal.clamp(0, MAX_LIFESTEAL) as u32,
            melee_reflection_permille: reflection.clamp(0, MAX_MELEE_REFLECTION) as u32,
            spell_lifesteal_permille: spell_lifesteal.clamp(0, MAX_LIFESTEAL) as u32,
            health_regen,
            mana_regen,
        }
    }

    /// The pools of [`Stats::of`] alone (maximum health and mana and their regeneration),
    /// equal to its fields: control immunities and the weapon's profile change none of
    /// them, so neither is looked up.
    pub fn pools(catalog: &Catalog, e: &Entity, research: &[Id]) -> Pools {
        let d = catalog.get(e.definition);
        let (_, row) = level_row(d, e);
        let mut max_hp =
            i64::from(row.map_or(d.body.as_ref().map_or(0, |b| b.max_hp), |l| l.max_hp));
        let mut max_mana = i64::from(row.map_or(
            d.behaviors.abilities.as_ref().map_or(0, |a| a.max_mana),
            |l| l.max_mana,
        ));
        let mut health_regen = row.map_or(0.0, |l| l.health_regen_per_second);
        let mut mana_regen = row.map_or(
            d.behaviors
                .abilities
                .as_ref()
                .map_or(0.0, |a| a.mana_regen_per_second),
            |l| l.mana_regen_per_second,
        );
        let (bonus_hp, _, _, bonus_mana) = crate::items::flat_stats(catalog, e);
        max_hp += bonus_hp;
        max_mana += bonus_mana;
        for id in research {
            let Some(r) = catalog.content.rules.research.get(id) else {
                continue;
            };
            for effect in r.effects.iter().filter(|e| e.units.contains(&d.id)) {
                max_hp += i64::from(effect.max_hp.unwrap_or(0));
            }
        }
        if !e.statuses.is_empty() || e.equipment.is_some() || e.scripted.is_some() {
            let mut add = |m: &crate::abilities::library::Modifiers| {
                max_hp += m.max_hp;
                max_mana += m.max_mana;
                health_regen += m.health_regen;
                mana_regen += m.mana_regen;
            };
            // Immunities only take slows and roots out of a modifier.
            crate::abilities::statuses::spell_modifiers_with(catalog, e, 0, &mut add);
            crate::items::non_spell_modifiers(catalog, e, &mut add);
            script_modifiers(e, &mut add);
        }
        let pools = Pools {
            max_hp: max_hp.clamp(0, i64::from(u32::MAX)) as u32,
            max_mana: max_mana.clamp(0, i64::from(u32::MAX)) as u32,
            health_regen,
            mana_regen,
        };
        debug_assert!({
            let all = Self::of(catalog, e, research);
            all.max_hp == pools.max_hp
                && all.max_mana == pools.max_mana
                && all.health_regen.to_bits() == pools.health_regen.to_bits()
                && all.mana_regen.to_bits() == pools.mana_regen.to_bits()
        });
        pools
    }

    /// Weapon damage rounded to whole points (old `Math.round`).
    pub fn damage_points(&self) -> u64 {
        (self.damage_milli + 500) / 1000
    }
}

/// The level reached by experience and its row of the progression table, if any.
fn level_row<'a>(
    d: &'a canopy_content::game::Definition,
    e: &Entity,
) -> (u32, Option<&'a canopy_content::game::Level>) {
    let levels = d.behaviors.progression.as_ref().map(|p| &p.levels);
    let experience = e.progression.as_ref().map_or(0, |p| p.experience);
    match levels {
        Some(levels) if !levels.is_empty() => {
            let reached = levels.iter().filter(|l| l.experience <= experience).count();
            (reached as u32, Some(&levels[reached.saturating_sub(1)]))
        }
        _ => (d.level.unwrap_or(1), None),
    }
}

/// The entity's level (`Stats::of(..).level` without the rest).
pub fn level(catalog: &Catalog, e: &Entity) -> u32 {
    level_row(catalog.get(e.definition), e).0
}

/// Maximum health without research (definition, level, items and statuses).
pub fn max_hp(catalog: &Catalog, e: &Entity) -> u32 {
    Stats::pools(catalog, e, &[]).max_hp
}

/// Movement speed research gives `e` (permille).
pub fn research_move_speed(catalog: &Catalog, e: &Entity, research: &[Id]) -> i64 {
    if research.is_empty() {
        return 0;
    }
    let id = catalog.id(e.definition);
    research
        .iter()
        .filter_map(|r| catalog.content.rules.research.get(r.as_str()))
        .flat_map(|r| &r.effects)
        .filter(|effect| effect.units.contains(id))
        .map(|effect| i64::from(effect.move_speed_permille.unwrap_or(0)))
        .sum()
}

/// Movement speed in permille of the authored speed: research and modifiers, then the
/// strongest shell slow unless immune, clamped to [`MOVE_SPEED_RANGE`] (old `entityStats`).
pub fn move_speed_permille(catalog: &Catalog, e: &Entity, research: &[Id]) -> u32 {
    let base = 1000 + research_move_speed(catalog, e, research);
    if e.statuses.is_empty() && e.equipment.is_none() && e.scripted.is_none() {
        return slowed(e, 0, base);
    }
    let immunities = crate::abilities::statuses::control_immunities(catalog, e);
    let immune = immunities & crate::abilities::library::control::MOVE_SLOW != 0;
    let mut speed: i64 = base;
    let mut add = |m: &crate::abilities::library::Modifiers| {
        speed += if immune {
            m.move_speed_permille.max(0)
        } else {
            m.move_speed_permille
        };
    };
    crate::abilities::statuses::spell_modifiers_with(catalog, e, immunities, &mut add);
    crate::items::non_spell_modifiers(catalog, e, &mut add);
    script_modifiers(e, &mut add);
    slowed(e, immunities, speed)
}

/// The bonuses a map script gave `e` (`Unit.SetBonus`, D206), after its items'.
fn script_modifiers(e: &Entity, add: &mut impl FnMut(&crate::abilities::library::Modifiers)) {
    if let Some(s) = e.scripted.as_ref().filter(|s| !s.bonus.is_empty()) {
        add(&s.bonus.modifiers());
    }
}

fn slowed(e: &Entity, immunities: u8, speed: i64) -> u32 {
    let immune = immunities & crate::abilities::library::control::MOVE_SLOW != 0;
    let slow = if immune {
        0
    } else {
        e.unit.as_ref().map_or(0, |u| u.combat.slow()).min(1000)
    };
    // Old `Math.round(speed · (1000 − slow) / 1000)`.
    let scaled = (speed as f64 * f64::from(1000 - slow) / 1000.0 + 0.5).floor();
    (scaled as i64).clamp(i64::from(MOVE_SPEED_RANGE.0), i64::from(MOVE_SPEED_RANGE.1)) as u32
}

/// The sum of one modifier over everything the entity carries and suffers (items, item
/// statuses, spell statuses, a script's bonus): cheap for what holds none of them.
pub fn total(catalog: &Catalog, e: &Entity, key: crate::abilities::library::Key) -> f64 {
    if e.statuses.is_empty() && e.equipment.is_none() && e.scripted.is_none() {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut add = |m: &crate::abilities::library::Modifiers| {
        if m.has(key) {
            sum += m.get(key);
        }
    };
    crate::abilities::statuses::spell_modifiers_with(catalog, e, 0, &mut add);
    crate::items::non_spell_modifiers(catalog, e, &mut add);
    script_modifiers(e, &mut add);
    sum
}

/// Thousandths the entity's spell areas are scaled by (1000 unchanged).
pub fn area_permille(catalog: &Catalog, e: &Entity) -> i64 {
    (1000 + total(catalog, e, crate::abilities::library::Key::AreaPermille) as i64).clamp(500, 3000)
}

/// Extra range of the entity's aimed spells, world units.
pub fn cast_range(catalog: &Catalog, e: &Entity) -> f64 {
    total(catalog, e, crate::abilities::library::Key::CastRange)
}
