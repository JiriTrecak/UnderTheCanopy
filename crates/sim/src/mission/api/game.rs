//! `Match`: the match's clock, its end, its options and rewards.

use super::{Api, Args, Reply, one};
use crate::mission::{TICKS_PER_SECOND, effect::MissionEffect, sandbox::Scalar};
use canopy_content::placement::Owner;

pub fn get_time(api: &mut Api, _: &Args) -> Reply {
    one(Scalar::number(
        f64::from(api.state.tick) / f64::from(TICKS_PER_SECOND),
    ))
}

pub fn get_tick(api: &mut Api, _: &Args) -> Reply {
    one(Scalar::Integer(i64::from(api.state.tick)))
}

pub fn win(api: &mut Api, a: &Args) -> Reply {
    let owner = side(api, a)?;
    api.effect(MissionEffect::Win(owner))
}

pub fn lose(api: &mut Api, a: &Args) -> Reply {
    let owner = side(api, a)?;
    api.effect(MissionEffect::Lose(owner))
}

/// The player whose side `Match.Win`/`Lose` names: a player, or the first player of a
/// team.
fn side(api: &Api, a: &Args) -> Result<Owner, String> {
    let who = a.get(0);
    let owner = match who.team() {
        Ok(team) => api
            .team(team)
            .first()
            .copied()
            .ok_or("That team has no player in this match")?,
        Err(_) => who.player()?,
    };
    if owner == Owner::Nobody {
        return Err("Nobody wins or loses".into());
    }
    Ok(owner)
}

pub fn set_reward_rates(api: &mut Api, a: &Args) -> Reply {
    let gold = a.get(0).number()?;
    let experience = a.get(1).number()?;
    api.effect(MissionEffect::RewardRates(crate::state::RewardRates {
        bounty_permille: (gold * 10.0).round() as u32,
        experience_permille: (experience * 10.0).round() as u32,
    }))
}

pub fn get_option(api: &mut Api, a: &Args) -> Reply {
    let key = a.get(0).text()?;
    one(api
        .draft
        .options
        .get(key)
        .map_or(Scalar::Nil, |v| Scalar::String(v.clone())))
}

pub fn is_campaign(api: &mut Api, _: &Args) -> Reply {
    one(Scalar::Boolean(api.state.campaign.is_some()))
}

/// The campaign's level; "normal" outside a campaign.
pub fn get_difficulty(api: &mut Api, _: &Args) -> Reply {
    let level = api
        .state
        .campaign
        .as_ref()
        .map_or(crate::setup::Difficulty::Normal, |c| c.difficulty);
    one(Scalar::String(level.name().to_string()))
}
