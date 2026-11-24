//! What a viewer sees of the mission: its cinema, interface and objectives, with each
//! bound node's live value (`UI.Bind`, docs/scripting.md) read from the state. The view
//! builds this for every viewer; it never changes the mission.

use crate::{
    catalog::Catalog,
    state::State,
    view::{Bound, MissionView},
};
use canopy_content::placement::Owner;

/// A binding's value now (`UI.Bind`); `None` when what it names is not there.
fn binding(
    state: &State,
    catalog: &Catalog,
    m: &super::MissionState,
    binding: &super::sandbox::Scalar,
) -> Option<Bound> {
    use super::sandbox::Scalar;
    let clock = |ticks: u32| {
        let seconds = ticks.div_ceil(super::TICKS_PER_SECOND);
        format!("{}:{:02}", seconds / 60, seconds % 60)
    };
    let text = |v: &Scalar| match v {
        Scalar::String(s) => s.clone(),
        Scalar::Integer(n) => n.to_string(),
        Scalar::Number(n) => format!("{}", (n * 10.0).round() / 10.0),
        Scalar::Boolean(b) => b.to_string(),
        _ => String::new(),
    };
    if let Scalar::Handle(h) = binding.field("unit") {
        let e = super::entity_named(state, &h.key).and_then(|id| state.entities.get(id))?;
        let alive = e.hp.is_none_or(|hp| hp > 0);
        let stats = crate::stats::Stats::of(catalog, e, crate::stats::research(state, e.owner));
        let (now, most) = match binding.field("stat") {
            Scalar::String(s) if s == "mana" => {
                (e.caster.as_ref().map_or(0, |c| c.mana), stats.max_mana)
            }
            _ => (if alive { e.hp.unwrap_or(0) } else { 0 }, stats.max_hp),
        };
        return Some(Bound {
            text: format!("{now} / {most}"),
            fill: Some(if most == 0 {
                0.0
            } else {
                now as f32 / most as f32
            }),
        });
    }
    if let Scalar::Handle(h) = binding.field("player") {
        let owner = match h.key.parse::<u8>() {
            Ok(n) if n >= 1 => Owner::Player(n - 1),
            _ => Owner::Nobody,
        };
        let Scalar::String(item) = binding.field("stock") else {
            return None;
        };
        let amount = state
            .wallets
            .get(&owner)
            .and_then(|w| w.get(item.as_str()))
            .copied()
            .unwrap_or(0);
        return Some(Bound {
            text: amount.to_string(),
            fill: None,
        });
    }
    if let Scalar::String(name) = binding.field("timer") {
        let t = m.timers.iter().find(|t| &t.name == name)?;
        let left = t.due.saturating_sub(state.tick);
        return Some(Bound {
            text: clock(left),
            fill: t.every.map(|every| left as f32 / every.max(1) as f32),
        });
    }
    if let Scalar::String(key) = binding.field("store") {
        let value = m.store.get(key)?;
        return Some(Bound {
            text: text(value),
            fill: match value {
                Scalar::Number(n) => Some(n.clamp(0.0, 1.0) as f32),
                _ => None,
            },
        });
    }
    Some(Bound {
        text: clock(state.tick),
        fill: None,
    })
}

pub fn view(
    state: &State,
    catalog: &Catalog,
    m: &super::MissionState,
    viewer: Option<Owner>,
) -> MissionView {
    let mut cinema = m.cinema.clone();
    // An observer sees what everyone is shown.
    let player = super::audience::viewer(viewer);
    cinema.cues.retain(|c| c.audience.reaches(player));
    let ui: Vec<super::ui::Setting> = m.ui.for_player(player).into_iter().cloned().collect();
    let bound = ui
        .iter()
        .filter(|s| s.field == super::ui::Field::Bind)
        .filter_map(|s| Some((s.path.clone(), binding(state, catalog, m, &s.value)?)))
        .collect();
    let mut animations: Vec<_> = m
        .cinema
        .animations
        .iter()
        // By the script's name: a placement, or `#<id>` for a unit the engine made.
        .filter_map(|a| Some((super::entity_named(state, &a.placement)?, a.clone())))
        .collect();
    animations.sort_by_key(|(id, _)| *id);
    MissionView {
        started: m.started,
        cinema,
        animations,
        ui,
        bound,
        hidden_doodads: state.hidden_doodads.iter().cloned().collect(),
        objective: m
            .objective_lines
            .iter()
            .rev()
            .find(|l| l.audience.reaches(player))
            .map_or_else(String::new, |l| l.text.clone()),
        objectives: m
            .objective_states
            .iter()
            .filter(|(id, _)| {
                m.objective_audiences
                    .get(*id)
                    .is_none_or(|a| a.reaches(player))
            })
            .map(|(id, state)| (id.clone(), *state))
            .collect(),
        dialogue: m
            .dialogue
            .iter()
            .rev()
            .find(|d| d.audience.reaches(player))
            .cloned(),
        paused: m.dialogue.iter().any(|d| d.cinematic && d.remaining > 0),
        clicks: m
            .listening
            .iter()
            .any(|l| l == super::spec::Event::UnitClicked.name()),
        error: m.error.clone(),
    }
}
