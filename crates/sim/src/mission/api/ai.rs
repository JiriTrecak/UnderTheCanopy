//! `Ai`: orders to the map's computer players (docs/campaign.md "Computer players"): their
//! waves, where the waves go, their behaviour, and waking a dormant one.

use super::{Api, Args, Reply, none};
use crate::{ai::campaign::Order, mission::effect::MissionEffect};
use canopy_content::{
    map::{Behaviour, WaveTarget},
    placement::{Activation, Owner},
};

pub fn set_waves(api: &mut Api, a: &Args) -> Reply {
    let on = a.get(1).flag()?;
    api.order(a, Order::Waves(on))
}

pub fn send_wave(api: &mut Api, a: &Args) -> Reply {
    api.order(a, Order::AttackNow)
}

pub fn set_target(api: &mut Api, a: &Args) -> Reply {
    let target = a.get(1);
    let target = match target.text() {
        Ok("Base") => WaveTarget::Base,
        Ok(_) => WaveTarget::Nearest,
        Err(_) => {
            let id = target.region()?;
            api.script
                .region(id)
                .ok_or_else(|| format!("Unknown region: {id}"))?;
            WaveTarget::Region(id.to_string())
        }
    };
    api.order(a, Order::Target(target))
}

pub fn set_behaviour(api: &mut Api, a: &Args) -> Reply {
    let behaviour = Behaviour::parse(&a.get(1).text()?.to_lowercase())
        .ok_or("behaviour must be Enum.Behaviour")?;
    api.order(a, Order::Behaviour(behaviour))
}

/// A dormant computer player arrives: its script-activated placements appear and it starts
/// playing. Nothing happens to one that is not dormant.
pub fn start(api: &mut Api, a: &Args) -> Reply {
    let player = api.computer(a)?;
    let dormant = api
        .state
        .campaign_ai
        .iter()
        .any(|m| m.player == player && m.dormant);
    if !dormant {
        return none();
    }
    let owner = Owner::Player(player);
    let arriving: Vec<String> = api
        .script
        .placements()
        .iter()
        .filter(|p| p.owner == owner && p.activation == Some(Activation::Script))
        .filter(|p| !api.draft.spawned.contains(&p.id))
        .map(|p| p.id.clone())
        .collect();
    for id in arriving {
        api.named(&id)?;
        api.draft.spawned.push(id.clone());
        let camp = api.script.camp_of(&id).map(|c| c.id.clone());
        api.effects.push(MissionEffect::Spawn {
            placement: id,
            camp,
        });
    }
    api.effect(MissionEffect::Ai {
        player,
        order: Order::Wake,
    })
}

impl Api<'_> {
    /// The computer player of the map a call names, zero-based.
    fn computer(&self, a: &Args) -> Result<u8, String> {
        match a.get(0).player()? {
            Owner::Player(p)
                if self
                    .script
                    .mission
                    .players
                    .iter()
                    .any(|c| c.player == p + 1) =>
            {
                Ok(p)
            }
            _ => Err("Takes a computer player of this map".into()),
        }
    }

    fn order(&mut self, a: &Args, order: Order) -> Reply {
        let player = self.computer(a)?;
        self.effect(MissionEffect::Ai { player, order })
    }
}
