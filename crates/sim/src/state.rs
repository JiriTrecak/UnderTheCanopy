//! The complete saved simulation state. Everything derived (spatial grids, navigation,
//! indexes) lives outside it and is rebuilt on load.

use crate::{
    entity::{Entities, Stock},
    mission::MissionState,
    vision::Knowledge,
};
use canopy_content::placement::Owner;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use std::collections::BTreeMap;

/// Monotonic id counters. Ids are never reused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Counters {
    pub entity: u32,
    pub job: u32,
    pub queue: u32,
    pub fact: u32,
    pub cast: u32,
    pub missile: u32,
    pub shell: u32,
    pub vision: u32,
}

impl Default for Counters {
    fn default() -> Self {
        Self {
            entity: 1,
            job: 1,
            queue: 1,
            fact: 1,
            cast: 1,
            missile: 1,
            shell: 1,
            vision: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FactKind {
    Command,
    Error,
    Produced,
    Consumed,
    Lost,
    Death,
    Released,
}

/// A player-facing event: rejected commands, production, losses.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub id: u32,
    pub tick: u32,
    pub owner: Owner,
    pub kind: FactKind,
    pub message: String,
    pub item: Option<canopy_content::Id>,
    pub amount: Option<u32>,
}

/// Most facts kept; older ones drop off.
pub const MAX_FACTS: usize = 128;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Accounting {
    pub produced: Stock,
    pub consumed: Stock,
    pub lost: Stock,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// One player of the winning side; its allies won with it ([`crate::victory::won`]).
    pub winner: Option<Owner>,
    pub defeated: Vec<Owner>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub tick: u32,
    /// Gameplay random generator (xorshift32); never zero.
    pub random: u32,
    pub counters: Counters,
    pub entities: Entities,
    pub wallets: BTreeMap<Owner, Stock>,
    pub accounting: Accounting,
    pub facts: Vec<Fact>,
    pub objectives: BTreeMap<Owner, u32>,
    pub cleared_camps: Vec<String>,
    pub outcome: Option<Outcome>,
    /// Campaign script progress; `None` outside missions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission: Option<MissionState>,
    /// What each team and player has seen (`vision`).
    pub knowledge: Knowledge,
    /// Jobs and completed research (economy).
    #[serde(default)]
    pub economy: crate::economy::EconomyState,
    /// Projectiles in flight, corpses and scripted damage (`combat`).
    #[serde(default)]
    pub combat: crate::combat::CombatState,
    /// What each AI player remembers, by player (`ai`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ai: Vec<crate::ai::Memory>,
    /// What each campaign computer player remembers, by player (`ai::campaign`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub campaign_ai: Vec<crate::ai::campaign::Memory>,
    /// Deliveries, persistent instances and queued reactions (`abilities`).
    #[serde(
        default,
        skip_serializing_if = "crate::abilities::AbilityWorld::is_empty"
    )]
    pub abilities: crate::abilities::AbilityWorld,
    /// When each tunnel mound lets its next unit under (`tunnels`).
    #[serde(default, skip_serializing_if = "crate::tunnels::Tunnels::is_empty")]
    pub tunnels: crate::tunnels::Tunnels,
    /// Map pings of the last few seconds (`Action::Ping`): presentation, outside the
    /// fingerprint, never read by the rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pings: Vec<Ping>,
    /// The campaign a mission is played in: its player, hero level cap and variables
    /// (`campaign`); `None` outside campaigns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign: Option<crate::campaign::CampaignState>,
    /// What each owner may not build, train or research (`campaign`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub tech: crate::campaign::TechLimits,
    /// Players who left a networked match and have not come back (D107, `Action::Away`):
    /// their human allies command their colony.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub away: std::collections::BTreeSet<u8>,
    /// Scenery objects a script hid (`Doodad.SetVisible`, D204), by id: not drawn, and the
    /// ground they closed is open.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub hidden_doodads: std::collections::BTreeSet<String>,
    /// Alliances a script set over the lobby's teams (`Player.SetAlliance`, D204).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alliances: Vec<crate::teams::Alliance>,
    /// Players who see what another sees (`Player.SetSharedVision`, D204): `(giver, receiver)`,
    /// ascending.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_vision: Vec<(u8, u8)>,
    /// How much kill bounties and experience pay, a script's rates (`Match.SetRewardRates`,
    /// D206): a Turbo mode doubles both.
    #[serde(default, skip_serializing_if = "RewardRates::is_normal")]
    pub reward_rates: RewardRates,
    /// Each player's stash (D214): items bought at a shop with a stash while none of their
    /// carriers stood near, oldest first.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stashes: BTreeMap<Owner, Vec<crate::items::stash::Stashed>>,
    /// Each player's last hits and denies of units (D221), for the HUD.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub farm: BTreeMap<Owner, Farm>,
}

/// A player's last hits (foes' units killed) and denies (their own side's).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Farm {
    pub last_hits: u32,
    pub denies: u32,
}

/// Permille of the authored kill bounties and experience paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RewardRates {
    pub bounty_permille: u32,
    pub experience_permille: u32,
}

impl Default for RewardRates {
    fn default() -> Self {
        Self {
            bounty_permille: 1000,
            experience_permille: 1000,
        }
    }
}

impl RewardRates {
    pub fn is_normal(&self) -> bool {
        *self == Self::default()
    }
}

/// A player's ping on the map, seen by their team.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ping {
    pub owner: Owner,
    /// Cell.
    pub x: u32,
    pub y: u32,
    pub tick: u32,
}

/// How long a ping shows: four seconds.
pub const PING_TICKS: u32 = 160;

impl State {
    pub fn new(seed: u32) -> Self {
        Self {
            tick: 0,
            random: if seed == 0 { 1 } else { seed },
            counters: Counters::default(),
            entities: Entities::default(),
            wallets: BTreeMap::new(),
            accounting: Accounting::default(),
            facts: Vec::new(),
            objectives: BTreeMap::new(),
            cleared_camps: Vec::new(),
            outcome: None,
            mission: None,
            knowledge: Knowledge::default(),
            economy: crate::economy::EconomyState::default(),
            combat: crate::combat::CombatState::default(),
            ai: Vec::new(),
            campaign_ai: Vec::new(),
            abilities: crate::abilities::AbilityWorld::default(),
            pings: Vec::new(),
            tunnels: Default::default(),
            campaign: None,
            tech: BTreeMap::new(),
            away: Default::default(),
            hidden_doodads: Default::default(),
            alliances: Vec::new(),
            shared_vision: Vec::new(),
            reward_rates: RewardRates::default(),
            stashes: BTreeMap::new(),
            farm: BTreeMap::new(),
        }
    }

    pub fn fact(&mut self, owner: Owner, kind: FactKind, message: impl Into<String>) {
        let id = self.counters.fact;
        self.counters.fact += 1;
        self.facts.push(Fact {
            id,
            tick: self.tick,
            owner,
            kind,
            message: message.into(),
            item: None,
            amount: None,
        });
        if self.facts.len() > MAX_FACTS {
            self.facts.remove(0);
        }
    }

    /// Next value of the gameplay generator (xorshift32).
    pub fn random(&mut self) -> u32 {
        let mut x = self.random;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random = x;
        x
    }

    /// A uniform integer below `count` from the state's generator, by rejection so every
    /// value is equally likely (old `randomBelow`).
    pub fn random_below(&mut self, count: u32) -> u32 {
        assert!(count > 0, "empty random range");
        let limit = (0x1_0000_0000u64 / u64::from(count)) * u64::from(count);
        loop {
            let value = u64::from(self.random());
            if value < limit {
                return (value % u64::from(count)) as u32;
            }
        }
    }
}
