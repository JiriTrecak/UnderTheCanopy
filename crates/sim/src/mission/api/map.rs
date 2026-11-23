//! The map script's own functions (D198, Warcraft III's triggers): units and buildings
//! created by definition, finding entities, who owns what and on which team, routes
//! through regions, and reviving heroes. Events reach the script's `on_<event>` functions
//! ([`super::super::state::MapEvent`]).

use super::{Api, Reply, Scalar, alive, cell, none, number, one, owner, text};
use crate::{entity::Milli, mission::effect::MissionEffect};
use canopy_content::{
    game::Kind,
    placement::{InitialConstruction, InitialState, Owner, Placement, Point},
};

pub const NAMES: [&str; 12] = [
    "create",
    "remove",
    "region",
    "level",
    "units",
    "heroes",
    "owner",
    "definition",
    "team",
    "players",
    "walk",
    "revive",
];

/// Entities `units` and `heroes` answer with at most.
pub const MOST_LISTED: usize = 100;
/// Regions a route walks through at most.
pub const MOST_WAYPOINTS: usize = 16;

impl Api<'_> {
    pub(super) fn map_call(&mut self, name: &str, a: &super::Args) -> Reply {
        match name {
            "create" => self.create(a),
            "region" => {
                let id = text(a.get(0), 120)?;
                let r = self
                    .script
                    .region(id)
                    .ok_or_else(|| format!("Unknown region: {id}"))?;
                Ok(vec![
                    Scalar::Integer(i64::from(r.x)),
                    Scalar::Integer(i64::from(r.y)),
                    Scalar::Number(r.radius),
                ])
            }
            "level" => one(match self.entity(a.get(0))? {
                Some(e) if e.progression.is_some() => {
                    Scalar::Integer(i64::from(crate::stats::level(self.catalog, e)))
                }
                _ => Scalar::Nil,
            }),
            "remove" => {
                let placement = self.placement(a.get(0))?;
                self.effect(MissionEffect::Remove {
                    placement: placement.id.clone(),
                })
            }
            "units" => self.units(a),
            "heroes" => self.heroes(a),
            "owner" => {
                let owner = self.placement(a.get(0))?.owner;
                let entity = self.entity(a.get(0))?;
                one(match entity.map_or(owner, |e| e.owner) {
                    Owner::Player(p) => Scalar::Integer(i64::from(p) + 1),
                    Owner::Nobody => Scalar::Nil,
                })
            }
            "definition" => {
                let placement = self.placement(a.get(0))?;
                one(Scalar::String(placement.definition.to_string()))
            }
            "team" => {
                let owner = self.player(a.get(0))?;
                one(self
                    .script
                    .teams
                    .team_of(owner)
                    .map_or(Scalar::Nil, |t| Scalar::Integer(i64::from(t) + 1)))
            }
            "players" => Ok(self
                .script
                .teams
                .owners()
                .iter()
                .filter_map(|o| match o {
                    Owner::Player(p) => Some(Scalar::Integer(i64::from(*p) + 1)),
                    Owner::Nobody => None,
                })
                .collect()),
            "walk" => self.walk(a),
            "revive" => self.revive(a),
            _ => Err(format!("Unknown mission function {name}")),
        }
    }

    /// A seated player, as `2` or `"player.2"`.
    fn player(&self, raw: &Scalar) -> Result<Owner, String> {
        let owner = match raw {
            Scalar::Integer(n) => u8::try_from(*n)
                .ok()
                .filter(|n| (1..=canopy_content::placement::MAX_PLAYERS).contains(n))
                .map(|n| Owner::Player(n - 1))
                .ok_or("Expected a player 1 to 32")?,
            raw => owner(raw)?,
        };
        if owner == Owner::Nobody || !self.script.seats(owner) {
            return Err("Expected a player of this match".into());
        }
        Ok(owner)
    }

    /// An owner: `none`, or a player as `2` or `"player.2"`.
    fn owner_of(&self, raw: &Scalar) -> Result<Owner, String> {
        match raw {
            Scalar::String(s) if s == "none" => Ok(Owner::Nobody),
            raw => self.player(raw),
        }
    }

    /// `create(definition, owner, x, y[, facing][, camp])`: a unit, a complete building or
    /// an item on the ground (owner `none`), from the next tick; a unit of nobody's may join
    /// a camp of the map's (a camp the script brings back). Answers its name.
    fn create(&mut self, a: &super::Args) -> Reply {
        let id = text(a.get(0), 120)?;
        let definition = self
            .definition(id)
            .filter(|d| matches!(d.kind, Kind::Unit | Kind::Building | Kind::Item))
            .ok_or_else(|| format!("Create requires a unit, building or item: {id}"))?;
        let owner = self.owner_of(a.get(1))?;
        let x = self.coordinate(a.get(2))?;
        let y = self.coordinate(a.get(3))?;
        let rotation = match a.get(4) {
            Scalar::Nil => 0.0,
            raw => number(raw, -360.0, 360.0)?,
        };
        let camp = match a.get(5) {
            Scalar::Nil => None,
            raw => {
                let id = text(raw, 120)?;
                if self.script.camp(id).is_none() {
                    return Err(format!("Unknown camp: {id}"));
                }
                if owner != Owner::Nobody || definition.kind != Kind::Unit {
                    return Err("Only units of nobody's join a camp".into());
                }
                Some(id.to_string())
            }
        };
        self.draft.created += 1;
        let name = format!("{}{}", crate::mission::CREATED, self.draft.created);
        let placement = Placement {
            activation: None,
            id: name.clone(),
            map_knowledge: None,
            definition: definition.id.clone(),
            position: Point {
                x,
                y,
                surface: None,
            },
            rotation,
            owner,
            initial_state: (definition.kind == Kind::Building).then(|| InitialState {
                construction: Some(InitialConstruction::Complete),
                ..InitialState::default()
            }),
            appearance: None,
            locked: None,
            vital: None,
        };
        self.created.push(placement.clone());
        self.effects.push(MissionEffect::Create {
            placement: Box::new(placement),
            camp,
        });
        one(Scalar::String(name))
    }

    /// `units([owner][, region][, definition])`: the names of the living units and
    /// buildings that match, in entity order, at most [`MOST_LISTED`].
    fn units(&self, a: &super::Args) -> Reply {
        let owner = match a.get(0) {
            Scalar::Nil => None,
            raw => Some(self.owner_of(raw)?),
        };
        let region = match a.get(1) {
            Scalar::Nil => None,
            raw => {
                let id = text(raw, 120)?;
                Some(
                    self.script
                        .region(id)
                        .ok_or_else(|| format!("Unknown region: {id}"))?,
                )
            }
        };
        let definition = match a.get(2) {
            Scalar::Nil => None,
            raw => {
                let id = text(raw, 120)?;
                Some(
                    self.catalog
                        .find(id)
                        .ok_or_else(|| format!("Unknown definition: {id}"))?,
                )
            }
        };
        Ok(self
            .state
            .entities
            .iter()
            .filter(|e| {
                alive(e)
                    && e.ready_tick <= self.state.tick
                    && matches!(self.catalog.kind(e.definition), Kind::Unit | Kind::Building)
                    && owner.is_none_or(|o| e.owner == o)
                    && definition.is_none_or(|d| e.definition == d)
                    && region.is_none_or(|r| {
                        let (x, y) = cell(e);
                        let (dx, dy) = (x - f64::from(r.x), y - f64::from(r.y));
                        dx * dx + dy * dy <= r.radius * r.radius
                    })
            })
            .take(MOST_LISTED)
            .map(|e| Scalar::String(crate::mission::script_name(e)))
            .collect())
    }

    /// `heroes(player)`: the names of the player's heroes, fallen ones too (`alive` tells).
    fn heroes(&self, a: &super::Args) -> Reply {
        let owner = self.player(a.get(0))?;
        Ok(self
            .state
            .entities
            .iter()
            .filter(|e| e.owner == owner && (e.unit.is_some() || self.systems.fallen(e)))
            .filter(|e| crate::abilities::actor::illusion(e).is_none())
            .filter(|e| {
                self.catalog
                    .get(e.definition)
                    .behaviors
                    .progression
                    .is_some()
            })
            .take(MOST_LISTED)
            .map(|e| Scalar::String(crate::mission::script_name(e)))
            .collect())
    }

    /// `walk(unit, region, …)`: the unit attack-moves through the regions in turn, on to
    /// the next once inside one (a lane), and keeps its last order there.
    fn walk(&mut self, a: &super::Args) -> Reply {
        let placement = self.placement(a.get(0))?;
        let behaviors = &self.placed(&placement)?.behaviors;
        if behaviors.movement.is_none() || behaviors.combat.is_none() {
            return Err(format!("{} cannot walk a route", placement.id));
        }
        let mut points = Vec::new();
        for raw in a.0.iter().skip(1) {
            let id = text(raw, 120)?;
            let region = self
                .script
                .region(id)
                .ok_or_else(|| format!("Unknown region: {id}"))?;
            points.push(crate::mission::state::Waypoint {
                at: Milli {
                    x: i32::try_from(region.x).unwrap_or(0) * Milli::CELL,
                    y: i32::try_from(region.y).unwrap_or(0) * Milli::CELL,
                },
                radius: region.radius,
            });
        }
        if points.is_empty() || points.len() > MOST_WAYPOINTS {
            return Err(format!("A route has 1 to {MOST_WAYPOINTS} regions"));
        }
        let id = placement.id.clone();
        self.draft.routes.retain(|r| r.unit != id);
        let first = points[0].at;
        self.draft.routes.push(crate::mission::state::Route {
            unit: id.clone(),
            entity: None,
            since: self.state.tick,
            points,
        });
        self.effects.push(MissionEffect::Move {
            placement: id,
            destination: first,
            attack_move: true,
        });
        none()
    }

    /// `revive(hero, x, y)`: a fallen hero stands again there with full health and mana.
    fn revive(&mut self, a: &super::Args) -> Reply {
        let placement = self.placement(a.get(0))?;
        let fallen = self
            .entity(a.get(0))?
            .is_some_and(|e| self.systems.fallen(e));
        if !fallen {
            return Err(format!("{} is no fallen hero", placement.id));
        }
        let x = self.coordinate(a.get(1))?;
        let y = self.coordinate(a.get(2))?;
        self.effect(MissionEffect::Revive {
            placement: placement.id.clone(),
            destination: Milli {
                x: (x * f64::from(Milli::CELL)).round() as i32,
                y: (y * f64::from(Milli::CELL)).round() as i32,
            },
        })
    }
}
