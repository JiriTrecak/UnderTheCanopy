//! What a map script gives one unit (D206): stat bonuses of its own (`Unit.SetBonus`) and
//! the map's own stats shown for it (`Unit.SetStat`, the map's `mission.stats`).

use crate::abilities::library::Modifiers;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A unit's script state, kept through saves.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptUnit {
    #[serde(skip_serializing_if = "ScriptBonus::is_empty")]
    pub bonus: ScriptBonus,
    /// The map's stats shown for it, by id: the value and the part of it that is a bonus.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub stats: BTreeMap<String, (i32, i32)>,
}

/// Stat bonuses a script gives a unit, added after its items' and statuses' modifiers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScriptBonus {
    pub max_hp: i64,
    pub max_mana: i64,
    pub damage: i64,
    pub armor: i64,
    /// Points per second.
    pub health_regen: f64,
    pub mana_regen: f64,
    pub attack_speed_permille: i64,
    pub move_speed_permille: i64,
    pub damage_permille: i64,
}

impl ScriptBonus {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// As the modifiers stats add.
    pub fn modifiers(&self) -> Modifiers {
        use crate::abilities::library::Key;
        let mut m = Modifiers::default();
        for (key, value) in [
            (Key::MaxHp, self.max_hp as f64),
            (Key::MaxMana, self.max_mana as f64),
            (Key::Damage, self.damage as f64),
            (Key::Armor, self.armor as f64),
            (Key::HealthRegen, self.health_regen),
            (Key::ManaRegen, self.mana_regen),
            (Key::AttackSpeedPermille, self.attack_speed_permille as f64),
            (Key::MoveSpeedPermille, self.move_speed_permille as f64),
            (Key::DamagePermille, self.damage_permille as f64),
        ] {
            m.set(key, value);
        }
        m
    }
}

impl ScriptUnit {
    pub fn is_empty(&self) -> bool {
        self.bonus.is_empty() && self.stats.is_empty()
    }
}
