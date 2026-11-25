//! The map script API (docs/scripting.md, D202): the implementations the spec's functions
//! bind ([`crate::mission::spec::FUNCTIONS`]), over a draft of the mission state.
//!
//! A call's arguments are checked against its signature ([`args`]), then its implementation
//! answers; inside a scene a call that does more than read is a numbered statement, played
//! as its [`Step`] says ([`scene`]). Calls read the game state as it was when the run began
//! and write only to the draft and the effect queue, so a failed run leaves no trace. Item
//! exchanges read their own writes within a run.

pub(super) mod ai;
mod args;
pub(super) mod campaign;
pub(super) mod casts;
pub(super) mod commands;
pub(super) mod debug;
mod events;
pub(super) mod game;
pub(super) mod gear;
pub(super) mod memory;
pub(super) mod places;
pub(super) mod players;
pub(super) mod present;
pub(super) mod scene;
pub(super) mod story;
pub(super) mod units;

pub(crate) use args::{Arg, Args};

use super::{
    Audience, Script, alive,
    effect::MissionEffect,
    log::Note,
    sandbox::{Handle, Host, Kind, SUSPEND, Scalar},
    spec::{self, Function, Step},
    state::{MAX_FACING, MAX_VARIABLE_TEXT, MissionState},
    systems::Systems,
};
use crate::{
    catalog::Catalog,
    entity::{Entity, EntityId, Milli},
    state::State,
};
use canopy_content::{
    Id,
    game::Definition,
    placement::{Activation, Owner, Placement},
};
use std::{cell::OnceCell, collections::BTreeMap};

/// API calls per run.
/// A backstop against a runaway script, far above what a map's run needs (D206).
pub const CALL_LIMIT: u32 = 4096;
/// Scripted damage events per run.
pub const MAX_DAMAGE: usize = 64;
/// Units a search answers at most.
const MOST_FOUND: usize = 1000;
/// Entries a value the script keeps (a stored value, a timer's or event's data, a setting)
/// holds at most, nested ones included.
const STORE_ENTRIES: usize = 512;

/// What an implementation answers: its values, or why it refuses.
pub(crate) type Reply = Result<Vec<Scalar>, String>;

pub(crate) struct Api<'a> {
    state: &'a State,
    catalog: &'a Catalog,
    script: &'a Script,
    systems: &'a dyn Systems,
    draft: MissionState,
    effects: Vec<MissionEffect>,
    /// Hero item slots as this run has changed them.
    equipment: BTreeMap<EntityId, Vec<Option<Id>>>,
    calls: u32,
    /// While the scene plays: the index of the next statement it reaches.
    cursor: Option<u32>,
    /// What this run created (`Unit.Create`), so it can order them before they exist.
    created: Vec<Placement>,
    /// Random numbers drawn this run (`Rng`).
    draws: u32,
    /// Regions a handler watches (`UnitEnteredRegion`, `UnitLeftRegion`).
    watched: Vec<String>,
    /// The run is due (not a skip between runs): its events are heard.
    due: bool,
    /// Entities by placement id, the first of each in id order, indexed at the first
    /// lookup of the run.
    placements: OnceCell<BTreeMap<&'a str, EntityId>>,
    /// What the run wrote for the map's maker ([`super::log`]): never part of the match.
    notes: Vec<Note>,
}

/// What a unit handle names, as the map placed it (D198): a placement of the map's, one
/// this run created, or else the entity itself.
struct Named<'a> {
    /// The placement's definition: the map's, even after a transformation.
    definition: &'a Definition,
    owner: Owner,
    /// A placement the map holds for the script (`Unit.Activate`).
    scripted: bool,
    entity: Option<&'a Entity>,
}

impl<'a> Api<'a> {
    pub(super) fn new(
        state: &'a State,
        catalog: &'a Catalog,
        script: &'a Script,
        systems: &'a dyn Systems,
        draft: MissionState,
        due: bool,
    ) -> Self {
        Self {
            state,
            catalog,
            script,
            systems,
            draft,
            effects: Vec::new(),
            equipment: BTreeMap::new(),
            calls: 0,
            cursor: None,
            created: Vec::new(),
            draws: 0,
            watched: Vec::new(),
            due,
            placements: OnceCell::new(),
            notes: Vec::new(),
        }
    }

    /// What the run wrote for the map's maker, its failure or success aside.
    pub(super) fn take_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    /// The draft and effects of a run whose script finished, once the draft is valid.
    pub(super) fn finish(mut self) -> Result<(MissionState, Vec<MissionEffect>), String> {
        self.draft.started = true;
        for (key, value) in &self.draft.store {
            if !store_valid(value) {
                return Err(format!(
                    "Stored value {key} must hold finite numbers and text of at most {MAX_VARIABLE_TEXT} characters"
                ));
            }
        }
        if self.draft.facing.len() > MAX_FACING {
            return Err(format!(
                "The script turns more than {MAX_FACING} units at once"
            ));
        }
        let damage = self
            .effects
            .iter()
            .filter(|e| matches!(e, MissionEffect::Damage { .. }))
            .count();
        if damage > MAX_DAMAGE {
            return Err(format!(
                "The script dealt damage more than {MAX_DAMAGE} times in a run"
            ));
        }
        Ok((self.draft, self.effects))
    }

    /// A call of `Namespace.Function`: its arguments checked, then answered (inside a scene,
    /// as the statement it is).
    fn call(&mut self, name: &str, values: Vec<Scalar>) -> Reply {
        let entry = spec::entry(name).ok_or_else(|| format!("No function {name}"))?;
        let args = args::decode(&entry.params, values, self.script.size)?;
        self.notes.extend(super::names::problems(
            name,
            &entry.params,
            args.values(),
            &self.catalog.content.text,
            self.script.layouts(),
        ));
        let function = entry.function;
        if function.query() || self.cursor.is_none() {
            if function.step == Step::Wait {
                return Err("works only inside a scene".into());
            }
            return self.counted(function, &args);
        }
        self.statement(function, &args)
    }

    /// The implementation, counted against the run's call budget (all but `Debug`'s, which
    /// must not change what a run may do).
    fn counted(&mut self, function: &Function, args: &Args) -> Reply {
        if function.name.starts_with("Debug.") {
            return (function.call)(self, args);
        }
        self.calls += 1;
        if self.calls > CALL_LIMIT {
            return Err(format!(
                "The script made more than {CALL_LIMIT} calls in a run"
            ));
        }
        (function.call)(self, args)
    }

    // Lookups.

    fn definition(&self, id: &str) -> Option<&'a Definition> {
        self.catalog.find(id).map(|def| self.catalog.get(def))
    }

    /// The entity a script name names: `#<n>` is entity `n`, any other name the first
    /// entity of that placement.
    fn lookup(&self, name: &str) -> Option<&'a Entity> {
        if let Some(id) = super::entity_number(name) {
            return self.state.entities.get(id);
        }
        let state = self.state;
        let index = self.placements.get_or_init(|| {
            let mut index = BTreeMap::new();
            for e in state.entities.iter() {
                if let Some(p) = e.placement.as_deref().filter(|p| !p.is_empty()) {
                    index.entry(p).or_insert(e.id);
                }
            }
            index
        });
        index.get(name).and_then(|&id| self.state.entities.get(id))
    }

    /// Whether the script may name a unit so: a placement, one this run created, or an
    /// entity of the match.
    fn known(&self, name: &str) -> bool {
        self.script.placement(name).is_some()
            || self.created.iter().any(|p| p.id == name)
            || self.lookup(name).is_some()
    }

    /// The entity a unit handle names: none before a scripted spawn, or once a unit the
    /// engine named (`created.<n>`, `#<n>`) is gone.
    fn entity(&self, name: &str) -> Result<Option<&'a Entity>, String> {
        let placed = self.script.placement(name).is_some()
            || self.created.iter().any(|p| p.id == name)
            || name.starts_with(super::CREATED)
            || name.starts_with('#');
        match self.lookup(name) {
            None if !placed => Err(format!("No unit {name}")),
            found => Ok(found),
        }
    }

    /// The living entity a unit handle names, refused when it is gone.
    fn living(&self, name: &str) -> Result<&'a Entity, String> {
        self.entity(name)?
            .filter(|e| alive(e))
            .ok_or_else(|| "The unit is gone".to_string())
    }

    /// What a unit handle names as the map placed it.
    fn named(&self, name: &str) -> Result<Named<'a>, String> {
        let placement = self
            .script
            .placement(name)
            .or_else(|| self.created.iter().find(|p| p.id == name));
        if let Some(p) = placement {
            let definition = self
                .definition(p.definition.as_str())
                .ok_or_else(|| format!("{name}: unknown definition"))?;
            return Ok(Named {
                definition,
                owner: p.owner,
                scripted: p.activation == Some(Activation::Script),
                entity: self.lookup(name),
            });
        }
        let e = self.lookup(name).ok_or_else(|| format!("No unit {name}"))?;
        Ok(Named {
            definition: self.catalog.get(e.definition),
            owner: e.owner,
            scripted: false,
            entity: Some(e),
        })
    }

    /// `owner` when it is nobody or seated in this match.
    fn seated(&self, owner: Owner) -> Result<Owner, String> {
        if self.script.seats(owner) {
            Ok(owner)
        } else {
            Err("The owner is not in this match".into())
        }
    }

    /// A player seated in this match (nobody is not).
    fn player_of_match(&self, owner: Owner) -> Result<Owner, String> {
        if owner == Owner::Nobody || !self.script.seats(owner) {
            return Err("Takes a player of this match".into());
        }
        Ok(owner)
    }

    /// Who an audience argument names (`Audience`): nil and `Enum.Audience.All` are
    /// everyone; a Player, a Team (its seated players) or a list of them, the players.
    fn audience(&self, audience: Arg) -> Result<Audience, String> {
        let Some(audience) = audience.opt().filter(|a| a.text().is_err()) else {
            return Ok(Audience::EVERYONE);
        };
        let mut players = Vec::new();
        let items: Vec<Arg> = match audience.list() {
            Ok(_) => audience.items()?.collect(),
            Err(_) => vec![audience],
        };
        for who in items {
            match who.team() {
                Ok(team) => players.extend(self.team(team).into_iter().filter_map(|o| match o {
                    Owner::Player(p) => Some(p),
                    Owner::Nobody => None,
                })),
                Err(_) => match who.player()? {
                    Owner::Player(p) => players.push(p),
                    Owner::Nobody => return Err("An audience is players, not nobody".into()),
                },
            }
        }
        Audience::players(players).ok_or_else(|| "An audience names at least one player".into())
    }

    fn effect(&mut self, effect: MissionEffect) -> Reply {
        self.effects.push(effect);
        none()
    }
}

impl Host for Api<'_> {
    fn call(&mut self, name: &'static str, args: Vec<Scalar>) -> Reply {
        Api::call(self, name, args).map_err(|reason| {
            if reason == SUSPEND {
                reason
            } else {
                format!("{name}: {reason}")
            }
        })
    }

    fn query(&self, name: &str) -> bool {
        spec::function(name).is_some_and(Function::query)
    }

    fn listening(&mut self, handlers: &[(String, Scalar)]) {
        self.listen(handlers);
    }

    fn events(&mut self) -> Vec<(String, Scalar)> {
        self.due_events()
    }

    fn scene(&mut self) -> Option<String> {
        self.scene_due()
    }
}

use args::{none, one};

pub(super) fn unit_handle(name: impl Into<String>) -> Scalar {
    Scalar::Handle(Handle::new(Kind::Unit, name))
}

pub(super) fn player_handle(owner: Owner) -> Scalar {
    Scalar::Handle(Handle::new(
        Kind::Player,
        match owner {
            Owner::Player(p) => (p + 1).to_string(),
            Owner::Nobody => "none".into(),
        },
    ))
}

fn team_handle(number: u8) -> Scalar {
    Scalar::Handle(Handle::new(Kind::Team, number.to_string()))
}

/// A value a persistent store may keep (D203): a stored value without handles, which
/// name things of one match only.
pub(super) fn persistent_valid(value: &Scalar) -> bool {
    match value {
        Scalar::Nil | Scalar::Handle(_) => false,
        Scalar::List(items) => items.iter().all(persistent_valid),
        Scalar::Table(entries) => entries.iter().all(|(_, v)| persistent_valid(v)),
        value => store_valid(value),
    }
}

/// A stored value's numbers are finite and its text within [`MAX_VARIABLE_TEXT`].
fn store_valid(value: &Scalar) -> bool {
    match value {
        Scalar::Number(n) => n.is_finite(),
        Scalar::String(s) => s.encode_utf16().count() <= MAX_VARIABLE_TEXT,
        value => nested(value, store_valid),
    }
}

/// Every number of a value is finite: what the saved state can hold (a NaN saves as
/// nothing and never loads).
fn finite(value: &Scalar) -> bool {
    match value {
        Scalar::Number(n) => n.is_finite(),
        value => nested(value, finite),
    }
}

/// Whether every entry of a list or table passes `test` (true for any other value).
fn nested(value: &Scalar, test: fn(&Scalar) -> bool) -> bool {
    match value {
        Scalar::List(items) => items.iter().all(test),
        Scalar::Table(entries) => entries.iter().all(|(_, v)| test(v)),
        _ => true,
    }
}

/// A value the script keeps in the saved state (a timer's or event's data, a setting):
/// within [`STORE_ENTRIES`] entries, every number finite.
fn keepable(value: &Scalar, what: &str) -> Result<(), String> {
    if count_entries(value) > STORE_ENTRIES {
        return Err(format!("{what} holds at most {STORE_ENTRIES} entries"));
    }
    if !finite(value) {
        return Err(format!("{what} holds only finite numbers"));
    }
    Ok(())
}

fn count_entries(value: &Scalar) -> usize {
    match value {
        Scalar::List(items) => 1 + items.iter().map(count_entries).sum::<usize>(),
        Scalar::Table(entries) => 1 + entries.iter().map(|(_, v)| count_entries(v)).sum::<usize>(),
        _ => 1,
    }
}

/// Half up, as the old game's `Math.round`.
fn round(value: f64) -> i32 {
    crate::math::round_half_up(value) as i32
}

fn milli(x: f64, y: f64) -> Milli {
    Milli {
        x: round(x * f64::from(Milli::CELL)),
        y: round(y * f64::from(Milli::CELL)),
    }
}

/// Seconds as ticks, at least one.
fn seconds_to_ticks(seconds: f64) -> u32 {
    ((seconds * f64::from(super::TICKS_PER_SECOND)).round() as u32).max(1)
}

/// Where scripts see an entity: a unit's navigation cell, or a static entity's placed
/// position.
fn cell(entity: &Entity) -> (f64, f64) {
    if entity.unit.is_some() {
        let (x, y) = entity.position.cell();
        (f64::from(x), f64::from(y))
    } else {
        let scale = f64::from(Milli::CELL);
        (
            f64::from(entity.position.x) / scale,
            f64::from(entity.position.y) / scale,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finite_numbers_are_kept() {
        let nan = Scalar::table(vec![("x".into(), Scalar::Number(f64::NAN))]);
        assert!(!finite(&Scalar::List(vec![nan.clone()])));
        assert!(keepable(&nan, "A timer's data").is_err());
        assert!(keepable(&Scalar::Number(2.5), "A timer's data").is_ok());
    }
}
