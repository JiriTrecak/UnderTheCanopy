//! The run's events (docs/scripting.md "Events"): what the script's handlers listen for,
//! and the events of a due run in order with their payloads (`spec::Event::payload`).

use super::{Api, alive, cell, player_handle, unit_handle};
use crate::mission::{
    TICKS_PER_SECOND,
    sandbox::{Handle, Kind, Scalar},
    script_name,
    spec::Event,
    state::MapEvent,
};
use canopy_content::{Id, placement::Owner};

impl Api<'_> {
    /// Notes what the top level's handlers listen for, and the regions they watch
    /// (`region` or `regions` of a region event's filter); the rest are forgotten.
    pub(super) fn listen(&mut self, handlers: &[(String, Scalar)]) {
        if !self.due {
            return;
        }
        let mut events: Vec<String> = handlers.iter().map(|(e, _)| e.clone()).collect();
        events.sort();
        events.dedup();
        self.draft.listening = events;
        let regional =
            |e: &str| e == Event::UnitEnteredRegion.name() || e == Event::UnitLeftRegion.name();
        let region = |r: &Scalar| match r {
            Scalar::Handle(h) if h.kind == Kind::Region => Some(h.key.clone()),
            _ => None,
        };
        let mut watched: Vec<String> = handlers
            .iter()
            .filter(|(e, _)| regional(e))
            .flat_map(|(_, filter)| {
                let many = match filter.field("regions") {
                    Scalar::List(list) => list.iter().filter_map(region).collect(),
                    _ => Vec::new(),
                };
                region(filter.field("region")).into_iter().chain(many)
            })
            .collect();
        watched.sort();
        watched.dedup();
        self.watched = watched;
    }

    /// A due run's events, in order: `MatchStart` (the first run only), the events noted
    /// since the last run, the timers due, units entering and leaving watched regions, and
    /// `Tick`.
    pub(super) fn due_events(&mut self) -> Vec<(String, Scalar)> {
        let mut out = Vec::new();
        if !self.due {
            return out;
        }
        let tick = self.state.tick;
        if !self.draft.started {
            out.push((
                Event::MatchStart.name().to_string(),
                Scalar::Table(Vec::new()),
            ));
        }
        let catalog = self.catalog;
        let hero = |definition: &Id| {
            catalog
                .find(definition.as_str())
                .is_some_and(|d| catalog.get(d).is_hero())
        };
        for event in std::mem::take(&mut self.draft.events) {
            let kind = event.kind();
            out.push((kind.name().to_string(), payload(event, hero)));
        }
        // Timers due, in the order they fall due (then were made).
        let mut due: Vec<usize> = (0..self.draft.timers.len())
            .filter(|&i| self.draft.timers[i].due <= tick)
            .collect();
        due.sort_by_key(|&i| (self.draft.timers[i].due, self.draft.timers[i].made));
        for &i in &due {
            let t = &self.draft.timers[i];
            out.push((
                Event::Timer.name().into(),
                Scalar::table(vec![
                    (
                        "timer".into(),
                        Scalar::Handle(Handle::new(Kind::Timer, &t.name)),
                    ),
                    ("name".into(), Scalar::String(t.name.clone())),
                    ("data".into(), t.data.clone()),
                ]),
            ));
        }
        for t in &mut self.draft.timers {
            if t.due <= tick
                && let Some(every) = t.every
            {
                // On its own beat, not the runs': a repeat keeps its period.
                while t.due <= tick {
                    t.due += every;
                }
            }
        }
        self.draft.timers.retain(|t| t.due > tick);
        self.region_events(&mut out);
        out.push((
            Event::Tick.name().into(),
            Scalar::table(vec![
                ("tick".into(), Scalar::Integer(i64::from(tick))),
                (
                    "seconds".into(),
                    Scalar::number(f64::from(tick) / f64::from(TICKS_PER_SECOND)),
                ),
            ]),
        ));
        out
    }

    /// Units that entered or left a watched region since the last run. A region first
    /// watched now is only taken note of.
    fn region_events(&mut self, out: &mut Vec<(String, Scalar)>) {
        let watched = std::mem::take(&mut self.watched);
        self.draft.inside.retain(|r, _| watched.contains(r));
        for id in &watched {
            let Some(r) = self.script.region(id) else {
                continue;
            };
            let (cx, cy, radius) = (f64::from(r.x), f64::from(r.y), r.radius);
            let now: Vec<(String, Owner)> = self
                .state
                .entities
                .iter()
                .filter(|e| e.unit.is_some() && alive(e) && e.ready_tick <= self.state.tick)
                .filter(|e| {
                    let (x, y) = cell(e);
                    crate::math::sq(x - cx) + crate::math::sq(y - cy) <= radius * radius
                })
                .map(|e| (script_name(e), e.owner))
                .collect();
            let names: Vec<String> = now.iter().map(|(n, _)| n.clone()).collect();
            let Some(before) = self.draft.inside.insert(id.clone(), names.clone()) else {
                continue;
            };
            let region = Scalar::Handle(Handle::new(Kind::Region, id));
            let crossed = |event: Event, unit: &str, owner: Owner| {
                (
                    event.name().to_string(),
                    Scalar::table(vec![
                        ("unit".into(), unit_handle(unit)),
                        ("region".into(), region.clone()),
                        ("owner".into(), player_handle(owner)),
                    ]),
                )
            };
            for (name, owner) in &now {
                if !before.contains(name) {
                    out.push(crossed(Event::UnitEnteredRegion, name, *owner));
                }
            }
            for name in before.iter().filter(|n| !names.contains(n)) {
                let owner = self.lookup(name).map_or(Owner::Nobody, |e| e.owner);
                out.push(crossed(Event::UnitLeftRegion, name, owner));
            }
        }
        self.watched = watched;
    }
}

/// A noted event's payload table, its fields as [`Event::payload`] lists them; `hero`
/// tells a hero's definition.
fn payload(event: MapEvent, hero: impl Fn(&Id) -> bool) -> Scalar {
    let t = |entries: Vec<(&str, Scalar)>| {
        Scalar::table(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    };
    let id = |id: &Id| Scalar::String(id.to_string());
    match event {
        MapEvent::Death {
            unit,
            owner,
            definition,
            killer,
            killer_unit,
            x,
            y,
        } => t(vec![
            ("unit", unit_handle(unit)),
            ("definition", id(&definition)),
            ("owner", player_handle(owner)),
            ("hero", Scalar::Boolean(hero(&definition))),
            ("killer", killer.map_or(Scalar::Nil, player_handle)),
            ("killerUnit", killer_unit.map_or(Scalar::Nil, unit_handle)),
            ("x", Scalar::Number(x)),
            ("y", Scalar::Number(y)),
        ]),
        MapEvent::Sold {
            ware,
            buyer,
            shop,
            player,
        } => t(vec![
            ("ware", Scalar::String(ware)),
            ("buyer", unit_handle(buyer)),
            ("shop", unit_handle(shop)),
            ("player", player_handle(player)),
        ]),
        MapEvent::Created {
            unit,
            owner,
            definition,
        }
        | MapEvent::Constructed {
            unit,
            owner,
            definition,
        } => t(vec![
            ("unit", unit_handle(unit)),
            ("definition", id(&definition)),
            ("owner", player_handle(owner)),
        ]),
        MapEvent::Objective { id, state } => t(vec![
            ("id", Scalar::String(id)),
            (
                "state",
                Scalar::String(super::story::objective_name(state).into()),
            ),
        ]),
        MapEvent::Leveled { unit, owner, level } => t(vec![
            ("unit", unit_handle(unit)),
            ("owner", player_handle(owner)),
            ("level", Scalar::Integer(i64::from(level))),
        ]),
        MapEvent::PickedUp { unit, owner, item } => t(vec![
            ("unit", unit_handle(unit)),
            ("owner", player_handle(owner)),
            ("item", id(&item)),
        ]),
        MapEvent::Defeated { player } => t(vec![("player", player_handle(player))]),
        MapEvent::Interface {
            player,
            node,
            action,
            index,
        } => t(vec![
            ("player", player_handle(player)),
            ("node", Scalar::String(node)),
            ("action", Scalar::String(action)),
            (
                "index",
                index.map_or(Scalar::Nil, |i| Scalar::Integer(i64::from(i) + 1)),
            ),
        ]),
        MapEvent::Damaged {
            unit,
            owner,
            definition,
            amount,
            source,
            source_owner,
            attack,
        } => t(vec![
            ("unit", unit_handle(unit)),
            ("owner", player_handle(owner)),
            ("definition", id(&definition)),
            ("amount", Scalar::Integer(i64::from(amount))),
            ("source", source.map_or(Scalar::Nil, unit_handle)),
            (
                "sourceOwner",
                source_owner.map_or(Scalar::Nil, player_handle),
            ),
            ("attack", Scalar::Boolean(attack)),
        ]),
        MapEvent::Cast {
            unit,
            owner,
            ability,
            target,
            x,
            y,
            item,
        } => t(vec![
            ("unit", unit_handle(unit)),
            ("owner", player_handle(owner)),
            ("ability", id(&ability)),
            ("target", target.map_or(Scalar::Nil, unit_handle)),
            ("x", Scalar::number(x)),
            ("y", Scalar::number(y)),
            ("item", item.as_ref().map_or(Scalar::Nil, id)),
        ]),
        MapEvent::Researched {
            player,
            research,
            building,
        } => t(vec![
            ("player", player_handle(player)),
            ("research", id(&research)),
            ("building", unit_handle(building)),
        ]),
        MapEvent::Trained {
            unit,
            owner,
            definition,
            building,
        } => t(vec![
            ("unit", unit_handle(unit)),
            ("owner", player_handle(owner)),
            ("definition", id(&definition)),
            ("building", unit_handle(building)),
        ]),
        MapEvent::Said { player, text } => t(vec![
            ("player", player_handle(player)),
            ("text", Scalar::String(text)),
        ]),
        MapEvent::Ended { winners } => t(vec![(
            "winners",
            Scalar::List(winners.into_iter().map(player_handle).collect()),
        )]),
        MapEvent::Raised { name, data } => t(vec![("name", Scalar::String(name)), ("data", data)]),
        MapEvent::Clicked { unit, player } => t(vec![
            ("unit", unit_handle(unit)),
            ("player", player_handle(player)),
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::state::ObjectiveState;

    /// Every field the spec lists for an event, and nothing else, is in its payload.
    #[test]
    fn payloads_hold_the_fields_the_spec_lists() {
        let id = || Id::new("unit.test").unwrap();
        let p = Owner::Player(0);
        let events = [
            MapEvent::Death {
                unit: "a".into(),
                owner: p,
                definition: id(),
                killer: Some(p),
                killer_unit: Some("b".into()),
                x: 1.0,
                y: 2.0,
            },
            MapEvent::Sold {
                ware: "w".into(),
                buyer: "a".into(),
                shop: "s".into(),
                player: p,
            },
            MapEvent::Created {
                unit: "a".into(),
                owner: p,
                definition: id(),
            },
            MapEvent::Objective {
                id: "o".into(),
                state: ObjectiveState::Active,
            },
            MapEvent::Leveled {
                unit: "a".into(),
                owner: p,
                level: 2,
            },
            MapEvent::PickedUp {
                unit: "a".into(),
                owner: p,
                item: id(),
            },
            MapEvent::Defeated { player: p },
            MapEvent::Interface {
                player: p,
                node: "n".into(),
                action: "a".into(),
                index: Some(0),
            },
            MapEvent::Damaged {
                unit: "a".into(),
                owner: p,
                definition: id(),
                amount: 3,
                source: Some("b".into()),
                source_owner: Some(p),
                attack: true,
            },
            MapEvent::Cast {
                unit: "a".into(),
                owner: p,
                ability: id(),
                target: Some("b".into()),
                x: 1.0,
                y: 2.0,
                item: Some(id()),
            },
            MapEvent::Researched {
                player: p,
                research: id(),
                building: "b".into(),
            },
            MapEvent::Trained {
                unit: "a".into(),
                owner: p,
                definition: id(),
                building: "b".into(),
            },
            MapEvent::Constructed {
                unit: "a".into(),
                owner: p,
                definition: id(),
            },
            MapEvent::Said {
                player: p,
                text: "t".into(),
            },
            MapEvent::Ended { winners: vec![p] },
            MapEvent::Raised {
                name: "n".into(),
                data: Scalar::Integer(1),
            },
            MapEvent::Clicked {
                unit: "a".into(),
                player: p,
            },
        ];
        for event in events {
            let kind = event.kind();
            let Scalar::Table(fields) = payload(event, |_| false) else {
                panic!("{kind:?}: a table");
            };
            let mut got: Vec<&str> = fields.iter().map(|(k, _)| k.as_str()).collect();
            let mut spec: Vec<&str> = kind
                .payload()
                .split(", ")
                .map(|f| f.split(':').next().unwrap().trim_end_matches('?'))
                .collect();
            got.sort_unstable();
            spec.sort_unstable();
            assert_eq!(got, spec, "{kind:?}");
        }
    }
}
