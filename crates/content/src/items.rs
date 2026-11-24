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

/// The stat-modifier keys, once. Every modifier shape derives from this table: the
/// authored [`ItemModifiers`] (each key's JSON name is its camelCase field name),
/// [`ModifierKey`] and the simulation's resolved modifiers. A row is
/// `Key field "jsonName": type`, the type as authored (`u32`, `i32`, `f64` or `bool`).
///
/// Invoke it with the name of a macro that takes the rows.
#[macro_export]
macro_rules! modifier_keys {
    ($then:ident) => {
        $then! {
            MaxHp max_hp "maxHp": u32,
            MaxMana max_mana "maxMana": u32,
            Damage damage "damage": i32,
            Armor armor "armor": i32,
            HealthRegen health_regen_per_second "healthRegenPerSecond": f64,
            ManaRegen mana_regen_per_second "manaRegenPerSecond": f64,
            DamagePermille damage_permille "damagePermille": i32,
            AttackSpeedPermille attack_speed_permille "attackSpeedPermille": i32,
            MoveSpeedPermille move_speed_permille "moveSpeedPermille": i32,
            CooldownReductionPermille cooldown_reduction_permille "cooldownReductionPermille": u32,
            LifestealPermille lifesteal_permille "lifestealPermille": u32,
            MeleeReflectionPermille melee_reflection_permille "meleeReflectionPermille": u32,
            /// Thousandths of the damage its holder deals other than by attacks returned as
            /// health (Dota's spell lifesteal, D209).
            SpellLifestealPermille spell_lifesteal_permille "spellLifestealPermille": u32,
            /// Extra reach of a ranged weapon, world units (a melee weapon's stays).
            AttackRange attack_range "attackRange": f64,
            /// Extra range of its holder's aimed spells and item uses, world units.
            CastRange cast_range "castRange": f64,
            /// Thousandths by which the areas of its holder's spells grow.
            AreaPermille area_permille "areaPermille": i32,
            Rooted rooted "rooted": bool,
            ControlImmune control_immune "controlImmune": bool,
            Invulnerable invulnerable "invulnerable": bool,
        }
    };
}

/// A modifier value as a number: integers as they are, flags as 0 or 1.
pub trait ModifierValue: Copy {
    /// Whether the key is a flag rather than an amount.
    const FLAG: bool;
    fn number(self) -> f64;
}

impl ModifierValue for u32 {
    const FLAG: bool = false;
    fn number(self) -> f64 {
        f64::from(self)
    }
}

impl ModifierValue for i32 {
    const FLAG: bool = false;
    fn number(self) -> f64 {
        f64::from(self)
    }
}

impl ModifierValue for f64 {
    const FLAG: bool = false;
    fn number(self) -> f64 {
        self
    }
}

impl ModifierValue for bool {
    const FLAG: bool = true;
    fn number(self) -> f64 {
        f64::from(u8::from(self))
    }
}

macro_rules! item_modifiers {
    ($($(#[$doc:meta])* $key:ident $field:ident $name:literal: $ty:ident,)*) => {
        /// Stat changes an item, aura or item status applies.
        #[skip_serializing_none]
        #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct ItemModifiers {
            $($(#[$doc])* pub $field: Option<$ty>,)*
        }

        /// A stat-modifier key ([`modifier_keys`]).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(u8)]
        pub enum ModifierKey {
            $($key,)*
        }

        impl ModifierKey {
            /// Every key, in table order: the amounts first, then the flags.
            pub const ALL: &[ModifierKey] = &[$(Self::$key,)*];

            /// The key's authored JSON name.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$key => $name,)*
                }
            }

            /// Whether the key is a flag rather than an amount.
            pub fn flag(self) -> bool {
                match self {
                    $(Self::$key => <$ty as ModifierValue>::FLAG,)*
                }
            }
        }

        impl ItemModifiers {
            /// The value authored for `key`, as a number (flags 0 or 1).
            pub fn value(&self, key: ModifierKey) -> Option<f64> {
                match key {
                    $(ModifierKey::$key => self.$field.map(ModifierValue::number),)*
                }
            }
        }
    };
}

modifier_keys!(item_modifiers);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_modifier_key_is_authored_under_its_name() {
        let mut authored = serde_json::Map::new();
        for &key in ModifierKey::ALL {
            let value = if key.flag() {
                serde_json::json!(true)
            } else {
                serde_json::json!(3)
            };
            authored.insert(key.name().to_string(), value);
        }
        let read: ItemModifiers =
            serde_json::from_value(serde_json::Value::Object(authored.clone())).unwrap();
        for &key in ModifierKey::ALL {
            let expected = if key.flag() { 1.0 } else { 3.0 };
            assert_eq!(read.value(key), Some(expected), "{}", key.name());
        }
        let written = serde_json::to_value(&read).unwrap();
        let written: Vec<&String> = written.as_object().unwrap().keys().collect();
        assert_eq!(written, authored.keys().collect::<Vec<_>>());
    }
}
