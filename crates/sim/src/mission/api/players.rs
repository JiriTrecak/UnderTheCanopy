//! `Player` and `Team`: the seats, their stock, heroes, research and sides.

use super::{Api, Args, MOST_FOUND, Reply, alive, one, player_handle, team_handle, unit_handle};
use crate::{
    mission::{
        effect::{MissionEffect, StockChange},
        sandbox::Scalar,
        script_name,
    },
    teams::Relation,
};
use canopy_content::{game::Kind, placement::Owner};

pub fn get(_: &mut Api, a: &Args) -> Reply {
    let n = a.get(0).integer()?;
    one(player_handle(Owner::Player((n - 1) as u8)))
}

pub fn nobody(_: &mut Api, _: &Args) -> Reply {
    one(player_handle(Owner::Nobody))
}

pub fn get_all(api: &mut Api, _: &Args) -> Reply {
    one(Scalar::List(
        api.script
            .teams
            .owners()
            .iter()
            .filter(|o| matches!(o, Owner::Player(_)))
            .map(|&o| player_handle(o))
            .collect(),
    ))
}

pub fn get_number(_: &mut Api, a: &Args) -> Reply {
    one(Scalar::Integer(match a.get(0).player()? {
        Owner::Player(p) => i64::from(p) + 1,
        Owner::Nobody => 0,
    }))
}

pub fn get_team(api: &mut Api, a: &Args) -> Reply {
    let owner = api.player_of_match(a.get(0).player()?)?;
    one(api
        .script
        .teams
        .team_of(owner)
        .map_or(Scalar::Nil, |t| team_handle(t + 1)))
}

pub fn is_ally(api: &mut Api, a: &Args) -> Reply {
    let (x, y) = (a.get(0).player()?, a.get(1).player()?);
    one(Scalar::Boolean(x == y || api.script.teams.allied(x, y)))
}

pub fn is_enemy(api: &mut Api, a: &Args) -> Reply {
    let (x, y) = (a.get(0).player()?, a.get(1).player()?);
    one(Scalar::Boolean(matches!(
        api.script.teams.relation(x, y),
        Relation::Enemy
    )))
}

/// The currency an argument names.
fn currency(api: &Api, id: &str) -> Result<canopy_content::Id, String> {
    api.definition(id)
        .filter(|d| d.kind == Kind::Item && d.currency == Some(true))
        .map(|d| d.id.clone())
        .ok_or_else(|| format!("{id} is no currency"))
}

pub fn get_stock(api: &mut Api, a: &Args) -> Reply {
    let owner = a.get(0).player()?;
    let item = currency(api, a.get(1).text()?)?;
    let amount = api
        .state
        .wallets
        .get(&owner)
        .and_then(|w| w.get(&item))
        .copied()
        .unwrap_or(0);
    one(Scalar::Integer(i64::from(amount)))
}

pub fn add_stock(api: &mut Api, a: &Args) -> Reply {
    stock(api, a, StockChange::Add(a.get(2).integer()? as i32))
}

pub fn set_stock(api: &mut Api, a: &Args) -> Reply {
    stock(api, a, StockChange::Set(a.get(2).integer()? as u32))
}

/// A change to a seated player's stock, made against the stock it finds when the run's
/// effects apply: two changes in one run add up as they read.
fn stock(api: &mut Api, a: &Args, change: StockChange) -> Reply {
    let owner = api.seated(a.get(0).player()?)?;
    if owner == Owner::Nobody {
        return Err("Stock belongs to a player".into());
    }
    let item = currency(api, a.get(1).text()?)?;
    api.effect(MissionEffect::Stock {
        owner,
        item,
        change,
    })
}

pub fn is_computer(api: &mut Api, a: &Args) -> Reply {
    let Owner::Player(p) = a.get(0).player()? else {
        return one(Scalar::Boolean(false));
    };
    one(Scalar::Boolean(
        api.state.ai.iter().any(|m| m.player == p)
            || api.state.campaign_ai.iter().any(|m| m.player == p),
    ))
}

/// The player's heroes, fallen ones too (`IsAlive` tells), never images.
pub fn get_heroes(api: &mut Api, a: &Args) -> Reply {
    let owner = api.player_of_match(a.get(0).player()?)?;
    one(Scalar::List(
        api.state
            .entities
            .iter()
            .filter(|e| e.owner == owner && (e.unit.is_some() || api.systems.fallen(e)))
            .filter(|e| crate::abilities::actor::illusion(e).is_none())
            .filter(|e| {
                api.catalog
                    .get(e.definition)
                    .behaviors
                    .progression
                    .is_some()
            })
            .take(MOST_FOUND)
            .map(|e| unit_handle(script_name(e)))
            .collect(),
    ))
}

pub fn get_unit_count(api: &mut Api, a: &Args) -> Reply {
    let owner = a.get(0).player()?;
    let id = a.get(1).text()?;
    let def = api
        .catalog
        .find(id)
        .filter(|&d| matches!(api.catalog.kind(d), Kind::Unit | Kind::Building))
        .ok_or_else(|| format!("{id} is no unit or building"))?;
    let count = api
        .state
        .entities
        .iter()
        .filter(|e| {
            e.owner == owner
                && e.definition == def
                && alive(e)
                && e.ready_tick <= api.state.tick
                && e.construction.is_none()
                && !api.systems.fallen(e)
        })
        .count();
    one(Scalar::Integer(count as i64))
}

pub fn find_units(api: &mut Api, a: &Args) -> Reply {
    let owner = a.get(0).player()?;
    api.find(a.get(1), Some(owner), None)
}

/// The research an argument names.
fn research(api: &Api, a: &Args) -> Result<(Owner, canopy_content::Id), String> {
    let owner = a.get(0).player()?;
    let id = a.get(1).text()?;
    let (research, _) = api
        .catalog
        .content
        .rules
        .research
        .get_key_value(id)
        .ok_or_else(|| format!("No research {id}"))?;
    Ok((owner, research.clone()))
}

pub fn add_research(api: &mut Api, a: &Args) -> Reply {
    let (owner, research) = self::research(api, a)?;
    api.effect(MissionEffect::Research {
        owner,
        research,
        add: true,
    })
}

pub fn remove_research(api: &mut Api, a: &Args) -> Reply {
    let (owner, research) = self::research(api, a)?;
    api.effect(MissionEffect::Research {
        owner,
        research,
        add: false,
    })
}

pub fn has_research(api: &mut Api, a: &Args) -> Reply {
    let (owner, research) = self::research(api, a)?;
    one(Scalar::Boolean(
        api.state.economy.researched(owner).contains(&research),
    ))
}

/// Two different players (zero-based), as alliances and shared vision pair them.
fn pair(a: &Args) -> Result<(u8, u8), String> {
    let (Owner::Player(p), Owner::Player(q)) = (a.get(0).player()?, a.get(1).player()?) else {
        return Err("Takes two players".into());
    };
    if p == q {
        return Err("Takes two different players".into());
    }
    Ok((p, q))
}

pub fn set_alliance(api: &mut Api, a: &Args) -> Reply {
    let (p, q) = pair(a)?;
    let allied = match a.get(2).text()? {
        "Ally" => Some(true),
        "Enemy" => Some(false),
        "Team" => None,
        _ => return Err("Takes Enum.Alliance.Ally, Enemy or Team".into()),
    };
    api.effect(MissionEffect::Alliance { a: p, b: q, allied })
}

pub fn set_shared_vision(api: &mut Api, a: &Args) -> Reply {
    let (giver, receiver) = pair(a)?;
    let on = a.get(2).flag()?;
    api.effect(MissionEffect::ShareVision {
        giver,
        receiver,
        on,
    })
}

pub fn get_alliance(api: &mut Api, a: &Args) -> Reply {
    let (x, y) = (a.get(0).player()?, a.get(1).player()?);
    // This run's own changes first, then the match's.
    let pending = api.effects.iter().rev().find_map(|e| match e {
        MissionEffect::Alliance { a, b, allied }
            if (Owner::Player(*a), Owner::Player(*b)) == (x, y)
                || (Owner::Player(*b), Owner::Player(*a)) == (x, y) =>
        {
            Some(*allied)
        }
        _ => None,
    });
    let relation = match pending {
        Some(Some(true)) => Relation::Ally,
        Some(Some(false)) => Relation::Enemy,
        Some(None) => api.script.teams.clone().with_alliances(&[]).relation(x, y),
        None => api.script.teams.relation(x, y),
    };
    one(Scalar::String(
        match relation {
            Relation::Own | Relation::Ally => "Ally",
            Relation::Enemy => "Enemy",
            Relation::Neutral => "Neutral",
        }
        .into(),
    ))
}

pub fn team_get(_: &mut Api, a: &Args) -> Reply {
    one(team_handle(a.get(0).integer()? as u8))
}

pub fn team_get_number(_: &mut Api, a: &Args) -> Reply {
    one(Scalar::Integer(i64::from(a.get(0).team()?)))
}

pub fn team_get_players(api: &mut Api, a: &Args) -> Reply {
    let team = a.get(0).team()?;
    one(Scalar::List(
        api.team(team).into_iter().map(player_handle).collect(),
    ))
}

impl Api<'_> {
    /// The seated owners of a team (from 1), in seating order.
    pub(super) fn team(&self, team: u8) -> Vec<Owner> {
        self.script
            .teams
            .owners()
            .iter()
            .copied()
            .filter(|&o| self.script.teams.team_of(o) == Some(team.saturating_sub(1)))
            .collect()
    }
}
