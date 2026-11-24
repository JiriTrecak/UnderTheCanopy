//! `Campaign` (docs/campaign.md "Mission script additions"): the campaign's variables and
//! the campaign player's tech.
//!
//! Like every call, they change nothing until the run succeeds: they queue
//! [`crate::campaign::Change`]s, and `Campaign.Get` reads the run's own earlier sets.

use super::{Api, Args, Reply, none, one};
use crate::{
    campaign::{self, Change},
    mission::{effect::MissionEffect, sandbox::Scalar, state::Variable},
};
use canopy_content::{Id, game::Kind};

impl Api<'_> {
    /// The value as this run left it, else as the campaign holds it.
    fn campaign_value(&self, key: &str) -> Option<Variable> {
        let queued = self.effects.iter().rev().find_map(|e| match e {
            MissionEffect::Campaign(Change::Set { name, value }) if name == key => {
                Some(value.clone())
            }
            _ => None,
        });
        match queued {
            Some(value) => value,
            None => self
                .state
                .campaign
                .as_ref()
                .and_then(|c| c.variables.get(key).cloned()),
        }
    }

    /// A unit, building or item definition, or a research.
    fn tech(&self, a: &Args) -> Result<Id, String> {
        let id = a.get(0).text()?;
        let known = self.catalog.find(id).is_some_and(|d| {
            matches!(
                self.catalog.kind(d),
                Kind::Unit | Kind::Building | Kind::Item
            )
        }) || self.catalog.content.rules.research.contains_key(id);
        if !known {
            return Err(format!("Unknown tech: {id}"));
        }
        Id::new(id).map_err(|_| format!("Unknown tech: {id}"))
    }
}

pub fn get(api: &mut Api, a: &Args) -> Reply {
    one(match api.campaign_value(a.get(0).text()?) {
        None => Scalar::Nil,
        Some(Variable::String(s)) => Scalar::String(s),
        Some(Variable::Integer(i)) => Scalar::Integer(i),
        Some(Variable::Number(n)) => Scalar::Number(n),
        Some(Variable::Boolean(b)) => Scalar::Boolean(b),
    })
}

pub fn set(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).text()?.to_string();
    let value = match a.get(1).raw() {
        Scalar::Nil => None,
        Scalar::String(s) => Some(Variable::String(s.clone())),
        Scalar::Integer(i) => Some(Variable::Integer(*i)),
        Scalar::Number(n) => Some(Variable::Number(*n)),
        Scalar::Boolean(b) => Some(Variable::Boolean(*b)),
        _ => return Err("A campaign value is a string, a number or a boolean".into()),
    };
    if let Some(value) = &value {
        // Count the variables as this run has left them.
        let mut variables = api
            .state
            .campaign
            .as_ref()
            .map(|c| c.variables.clone())
            .unwrap_or_default();
        for effect in &api.effects {
            if let MissionEffect::Campaign(Change::Set { name, value }) = effect {
                match value {
                    Some(v) => {
                        variables.insert(name.clone(), v.clone());
                    }
                    None => {
                        variables.remove(name);
                    }
                }
            }
        }
        campaign::check_variable(&variables, &name, value)?;
    }
    api.effects
        .push(MissionEffect::Campaign(Change::Set { name, value }));
    none()
}

pub fn allow(api: &mut Api, a: &Args) -> Reply {
    let id = api.tech(a)?;
    api.effect(MissionEffect::Campaign(Change::Allow(id)))
}

pub fn forbid(api: &mut Api, a: &Args) -> Reply {
    let id = api.tech(a)?;
    api.effect(MissionEffect::Campaign(Change::Forbid(id)))
}
