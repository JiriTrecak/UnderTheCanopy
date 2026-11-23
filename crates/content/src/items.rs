//! Hero item effects (`definition.itemEffect`).

use crate::Id;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

#[skip_serializing_none]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PermanentBonuses {
    pub max_hp: Option<u32>,
    pub damage: Option<u32>,
    pub armor: Option<u32>,
    pub max_mana: Option<u32>,
    /// Ability upgrades the hero keeps for good (as equipment's `upgrades`).
    pub upgrades: Option<Vec<String>>,
}

/// Stat changes an item, aura or item status applies.
#[skip_serializing_none]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemModifiers {
    pub max_hp: Option<u32>,
    pub max_mana: Option<u32>,
    pub damage: Option<i32>,
    pub armor: Option<i32>,
    pub health_regen_per_second: Option<f64>,
    pub mana_regen_per_second: Option<f64>,
    pub damage_permille: Option<i32>,
    pub attack_speed_permille: Option<i32>,
    pub move_speed_permille: Option<i32>,
    pub cooldown_reduction_permille: Option<u32>,
    pub lifesteal_permille: Option<u32>,
    pub melee_reflection_permille: Option<u32>,
    /// Thousandths of the damage its holder deals other than by attacks returned as health
    /// (Dota's spell lifesteal, D209).
    pub spell_lifesteal_permille: Option<u32>,
    /// Extra reach of a ranged weapon, world units (a melee weapon's stays).
    pub attack_range: Option<f64>,
    /// Extra range of its holder's aimed spells and item uses, world units.
    pub cast_range: Option<f64>,
    /// Thousandths by which the areas of its holder's spells grow.
    pub area_permille: Option<i32>,
    pub rooted: Option<bool>,
    pub control_immune: Option<bool>,
    pub invulnerable: Option<bool>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemStatus {
    pub duration_ticks: u32,
    pub modifiers: ItemModifiers,
    pub shield: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ActiveTarget {
    #[serde(rename = "self")]
    Caster,
    Allies,
    Enemies,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AuraTarget {
    Allies,
    Enemies,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActiveUse {
    pub cooldown_ticks: u32,
    pub charges: Option<u32>,
    pub target: ActiveTarget,
    pub radius: u32,
    pub heal: Option<u32>,
    pub mana: Option<u32>,
    pub heal_max_permille: Option<u32>,
    pub damage: Option<u32>,
    pub damage_type: Option<String>,
    pub status: Option<ItemStatus>,
    pub reduce_ability_cooldown_ticks: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemAura {
    pub radius: u32,
    pub target: AuraTarget,
    pub modifiers: ItemModifiers,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OnHit {
    pub every: u32,
    pub radius: u32,
    pub targets: u32,
    pub damage: Option<u32>,
    pub attack_damage_permille: Option<u32>,
    pub damage_type: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rescue {
    pub heal_max_permille: u32,
    pub invulnerable_ticks: u32,
    pub charges: u32,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum ItemEffect {
    #[serde(rename_all = "camelCase")]
    Equipment {
        damage: u32,
        armor: u32,
        max_hp: u32,
        modifiers: Option<ItemModifiers>,
        aura: Option<ItemAura>,
        active: Option<ActiveUse>,
        on_hit: Option<OnHit>,
        rescue: Option<Rescue>,
        /// Abilities the carrier has while it holds the item (D207): passives work at once,
        /// and the one ability that is not passive is the item's use, cast like a hero's own.
        abilities: Option<Vec<Id>>,
        /// When a computer player uses the item's use, as a unit binding's `ai`.
        ai: Option<crate::abilities::AbilityAi>,
        /// Ability upgrades its carrier has while it holds the item: a binding whose
        /// `upgrades` names one casts its upgraded ability instead.
        upgrades: Option<Vec<String>>,
        /// Charges a new item holds (D213); its use spends them and waits at none.
        charges: Option<u32>,
        /// The most charges it holds (stacking, regaining and adding stop there).
        max_charges: Option<u32>,
        /// Charges a use spends (1 without; 0: the use needs none).
        charge_cost: Option<u32>,
        /// A use spends every charge it holds (and needs at least one).
        spend_all_charges: Option<bool>,
        /// One charge comes back every this many ticks, up to the most.
        regain_ticks: Option<u32>,
        /// Another of the same item bought or picked up adds its charges to this one.
        stacks: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    Consumable {
        heal: u32,
        modifiers: Option<ItemModifiers>,
        aura: Option<ItemAura>,
        active: Option<ActiveUse>,
        on_hit: Option<OnHit>,
        rescue: Option<Rescue>,
        permanent: Option<PermanentBonuses>,
        on_pickup: Option<bool>,
        /// As on equipment; casting the use spends one of the item's charges.
        abilities: Option<Vec<Id>>,
        /// Uses of an ability consumable before it is gone (1 without).
        charges: Option<u32>,
        /// As on equipment.
        ai: Option<crate::abilities::AbilityAi>,
        /// The most charges it holds (stacking, regaining and adding stop there).
        max_charges: Option<u32>,
        /// Charges a use spends (1 without; 0: the use needs none).
        charge_cost: Option<u32>,
        /// A use spends every charge it holds (and needs at least one).
        spend_all_charges: Option<bool>,
        /// One charge comes back every this many ticks, up to the most.
        regain_ticks: Option<u32>,
        /// Another of the same item bought or picked up adds its charges to this one.
        stacks: Option<bool>,
    },
}

/// An item's charges, as one view of both kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChargeRules {
    pub initial: u32,
    pub max: Option<u32>,
    pub cost: u32,
    pub all: bool,
    pub regain_ticks: Option<u32>,
    pub stacks: bool,
    /// Gone when the last is spent (a consumable).
    pub consumed: bool,
}

impl ItemEffect {
    /// Its charges, when it has any (D213).
    pub fn charge_rules(&self) -> Option<ChargeRules> {
        let (initial, consumed, max, cost, all, regain, stacks) = match self {
            Self::Equipment {
                charges,
                max_charges,
                charge_cost,
                spend_all_charges,
                regain_ticks,
                stacks,
                ..
            } => (
                (*charges)?,
                false,
                max_charges,
                charge_cost,
                spend_all_charges,
                regain_ticks,
                stacks,
            ),
            Self::Consumable {
                charges,
                max_charges,
                charge_cost,
                spend_all_charges,
                regain_ticks,
                stacks,
                ..
            } => (
                charges.unwrap_or(1),
                true,
                max_charges,
                charge_cost,
                spend_all_charges,
                regain_ticks,
                stacks,
            ),
        };
        Some(ChargeRules {
            initial,
            max: *max,
            cost: cost.unwrap_or(1),
            all: *all == Some(true),
            regain_ticks: regain.filter(|&t| t > 0),
            stacks: *stacks == Some(true),
            consumed,
        })
    }

    pub fn active(&self) -> Option<&ActiveUse> {
        match self {
            Self::Equipment { active, .. } | Self::Consumable { active, .. } => active.as_ref(),
        }
    }

    /// The abilities it gives its carrier (D207).
    pub fn abilities(&self) -> &[Id] {
        match self {
            Self::Equipment { abilities, .. } | Self::Consumable { abilities, .. } => {
                abilities.as_deref().unwrap_or(&[])
            }
        }
    }

    /// When a computer player uses the item's use.
    pub fn ai(&self) -> Option<&crate::abilities::AbilityAi> {
        match self {
            Self::Equipment { ai, .. } | Self::Consumable { ai, .. } => ai.as_ref(),
        }
    }

    /// The ability upgrades it gives its carrier while carried.
    pub fn upgrades(&self) -> &[String] {
        match self {
            Self::Equipment { upgrades, .. } => upgrades.as_deref().unwrap_or(&[]),
            Self::Consumable { .. } => &[],
        }
    }

    pub fn on_hit(&self) -> Option<&OnHit> {
        match self {
            Self::Equipment { on_hit, .. } | Self::Consumable { on_hit, .. } => on_hit.as_ref(),
        }
    }
}
