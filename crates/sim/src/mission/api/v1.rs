//! The map script API, version 1 (docs/scripting.md, D202), over the mission's
//! operations: each function of [`crate::mission::spec`] checks its typed arguments and
//! becomes one operation (so a scene numbers it as one statement), or is answered here
//! (handles, timers, the store, randomness, searches).

use super::{Api, Args, Reply, alive, cell, none, number, one, text};
use crate::mission::{
    TICKS_PER_SECOND, entity_by_placement,
    sandbox::{Handle, Kind, Scalar},
    spec,
    state::{MAX_STORE, MAX_TIMERS, MapEvent, ObjectiveState, TimerState},
};
use canopy_content::{game::Kind as DefKind, placement::Owner};

/// What a call becomes.
pub(super) enum Op {
    /// A mission operation with its arguments, and how its answer reads.
    Internal(&'static str, Vec<Scalar>, Ret),
    /// Answered by [`Api::native`].
    Native,
}

/// How an operation's answer becomes the script's.
#[derive(Clone, Copy)]
pub(super) enum Ret {
    Same,
    /// A unit's name: its handle.
    Unit,
    /// Every answer a unit's name: a list of handles.
    Units,
    /// A player's number (nil: nobody): a handle.
    Player,
    /// Every answer a player's number: a list of handles.
    Players,
    /// A team's number: a handle.
    Team,
    /// Nothing.
    Nothing,
    /// Only the first answer.
    First,
}

/// Units a search answers at most.
const MOST_FOUND: usize = 100;
/// Entries a stored value holds at most, nested ones included.
const STORE_ENTRIES: usize = 512;

fn unit(raw: &Scalar) -> Result<Scalar, String> {
    match raw {
        Scalar::Handle(Handle {
            kind: Kind::Unit,
            key,
        }) => Ok(Scalar::String(key.clone())),
        _ => Err("Expected a Unit".into()),
    }
}

fn unit_or_nil(raw: &Scalar) -> Result<Scalar, String> {
    match raw {
        Scalar::Nil => Ok(Scalar::Nil),
        raw => unit(raw),
    }
}

/// A player as the operations take it: its number, or `none`.
fn player(raw: &Scalar) -> Result<Scalar, String> {
    match raw {
        Scalar::Handle(Handle {
            kind: Kind::Player,
            key,
        }) if key == "none" => Ok(Scalar::String("none".into())),
        Scalar::Handle(Handle {
            kind: Kind::Player,
            key,
        }) => Ok(Scalar::Integer(key.parse().map_err(|_| "Bad player")?)),
        _ => Err("Expected a Player".into()),
    }
}

fn owner_of(raw: &Scalar) -> Result<Owner, String> {
    match player(raw)? {
        Scalar::Integer(n) => Ok(Owner::Player((n - 1) as u8)),
        _ => Ok(Owner::Nobody),
    }
}

fn region(raw: &Scalar) -> Result<String, String> {
    match raw {
        Scalar::Handle(Handle {
            kind: Kind::Region,
            key,
        }) => Ok(key.clone()),
        _ => Err("Expected a Region".into()),
    }
}

fn team_number(raw: &Scalar) -> Result<u8, String> {
    match raw {
        Scalar::Handle(Handle {
            kind: Kind::Team,
            key,
        }) => key.parse().map_err(|_| "Bad team".into()),
        _ => Err("Expected a Team".into()),
    }
}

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

/// An options table's field.
fn option<'s>(raw: &'s Scalar, name: &str, known: &[&str]) -> Result<&'s Scalar, String> {
    if let Scalar::Table(entries) = raw {
        if let Some((k, _)) = entries.iter().find(|(k, _)| !known.contains(&k.as_str())) {
            return Err(format!("Unknown option {k} (known: {})", known.join(", ")));
        }
    } else if !raw.is_nil() && *raw != Scalar::List(Vec::new()) {
        return Err("Options are a table of named fields".into());
    }
    Ok(raw.field(name))
}

fn seconds_to_ticks(raw: &Scalar) -> Result<u32, String> {
    let s = number(raw, 0.025, 86_400.0)?;
    Ok(((s * f64::from(TICKS_PER_SECOND)).round() as u32).max(1))
}

fn count_entries(value: &Scalar) -> usize {
    match value {
        Scalar::List(items) => 1 + items.iter().map(count_entries).sum::<usize>(),
        Scalar::Table(entries) => 1 + entries.iter().map(|(_, v)| count_entries(v)).sum::<usize>(),
        _ => 1,
    }
}

impl<'a> Api<'a> {
    /// What a call of `name` becomes.
    pub(super) fn translate(&self, name: &str, a: &Args) -> Result<Op, String> {
        use Ret::*;
        let i = |op: &'static str, args: Vec<Scalar>, ret: Ret| Ok(Op::Internal(op, args, ret));
        match name {
            "Match.GetTick" => i("tick", vec![], Same),
            "Match.Win" => i("win", vec![self.winner(a.get(0))?], Nothing),
            "Match.Lose" => i("lose", vec![self.winner(a.get(0))?], Nothing),
            "Match.GetDifficulty" => i("difficulty", vec![], Same),
            "Player.GetAll" => i("players", vec![], Players),
            "Player.GetTeam" => i("team", vec![player(a.get(0))?], Team),
            "Player.GetStock" => i("stock", vec![player(a.get(0))?, a.get(1).clone()], Same),
            "Player.AddStock" => i(
                "give_stock",
                vec![player(a.get(0))?, a.get(1).clone(), a.get(2).clone()],
                Nothing,
            ),
            "Player.GetHeroes" => i("heroes", vec![player(a.get(0))?], Units),
            "Player.CountUnits" => i("count", vec![player(a.get(0))?, a.get(1).clone()], Same),
            "Unit.Create" => {
                let o = a.get(4);
                let facing = option(o, "facing", &["facing", "camp"])?.clone();
                let camp = option(o, "camp", &["facing", "camp"])?.clone();
                i(
                    "create",
                    vec![
                        a.get(0).clone(),
                        player(a.get(1))?,
                        a.get(2).clone(),
                        a.get(3).clone(),
                        facing,
                        camp,
                    ],
                    Unit,
                )
            }
            "Item.Create" => i(
                "create",
                vec![
                    a.get(0).clone(),
                    Scalar::String("none".into()),
                    a.get(1).clone(),
                    a.get(2).clone(),
                ],
                Unit,
            ),
            "Unit.Spawn" => i("spawn", vec![unit(a.get(0))?], Nothing),
            "Unit.Remove" => i("remove", vec![unit(a.get(0))?], Nothing),
            "Unit.IsAlive" => i("alive", vec![unit(a.get(0))?], Same),
            "Unit.GetDefinition" => i("definition", vec![unit(a.get(0))?], Same),
            "Unit.GetOwner" => i("owner", vec![unit(a.get(0))?], Player),
            "Unit.SetOwner" => i(
                "transfer",
                vec![unit(a.get(0))?, player(a.get(1))?],
                Nothing,
            ),
            "Unit.Damage" => i(
                "damage",
                vec![unit(a.get(0))?, a.get(1).clone(), unit_or_nil(a.get(2))?],
                Same,
            ),
            "Unit.Kill" => i(
                "damage",
                vec![unit(a.get(0))?, Scalar::Integer(100_000), Scalar::Nil],
                Same,
            ),
            "Unit.Recover" => i("recover", vec![unit(a.get(0))?], Nothing),
            "Unit.SetPosition" => i(
                "place",
                vec![unit(a.get(0))?, a.get(1).clone(), a.get(2).clone()],
                Nothing,
            ),
            "Unit.IssueStop" => i("stop", vec![unit(a.get(0))?], Nothing),
            "Unit.GetPosition" => i("position", vec![unit(a.get(0))?], Same),
            "Unit.GetLevel" => i("level", vec![unit(a.get(0))?], Same),
            "Unit.Revive" => i(
                "revive",
                vec![unit(a.get(0))?, a.get(1).clone(), a.get(2).clone()],
                Nothing,
            ),
            "Unit.Transform" => i(
                "transform",
                vec![
                    unit(a.get(0))?,
                    a.get(1).clone(),
                    player(a.get(2))?,
                    a.get(3).clone(),
                ],
                Same,
            ),
            "Unit.HasItem" => i("has_item", vec![unit(a.get(0))?, a.get(1).clone()], Same),
            "Unit.GiveItem" => i("give_item", vec![unit(a.get(0))?, a.get(1).clone()], Same),
            "Unit.TakeItem" => i("take_item", vec![unit(a.get(0))?, a.get(1).clone()], Same),
            "Unit.IsInRegion" => i(
                "in_region",
                vec![unit(a.get(0))?, Scalar::String(region(a.get(1))?)],
                Same,
            ),
            "Unit.HasArrived" => i(
                "arrived",
                vec![unit(a.get(0))?, a.get(1).clone(), a.get(2).clone()],
                Same,
            ),
            "Unit.IssueMove" => i(
                "move",
                vec![unit(a.get(0))?, a.get(1).clone(), a.get(2).clone()],
                Nothing,
            ),
            "Unit.IssueAttackMove" => i(
                "attack_move",
                vec![unit(a.get(0))?, a.get(1).clone(), a.get(2).clone()],
                Nothing,
            ),
            "Unit.IssueAttack" => i("attack", vec![unit(a.get(0))?, unit(a.get(1))?], Nothing),
            "Unit.IssueFollow" => i("follow", vec![unit(a.get(0))?, unit(a.get(1))?], Nothing),
            "Unit.IssueRoute" => {
                let Scalar::List(regions) = a.get(1) else {
                    return Err("Takes a list of regions".into());
                };
                let mut args = vec![unit(a.get(0))?];
                for r in regions {
                    args.push(Scalar::String(region(r)?));
                }
                i("walk", args, Nothing)
            }
            "Unit.IssueFace" => i(
                "face",
                vec![unit(a.get(0))?, a.get(1).clone(), a.get(2).clone()],
                Nothing,
            ),
            "Unit.Animate" => i(
                "animate",
                vec![unit(a.get(0))?, a.get(1).clone(), a.get(2).clone()],
                Nothing,
            ),
            "Unit.GetClicks" => i("clicks", vec![unit(a.get(0))?], Same),
            "Region.GetCenter" => i("region", vec![Scalar::String(region(a.get(0))?)], First),
            "Objective.Begin" => i("begin_objective", vec![a.get(0).clone()], Nothing),
            "Objective.Complete" => i("complete_objective", vec![a.get(0).clone()], Nothing),
            "Objective.Fail" => i("fail_objective", vec![a.get(0).clone()], Nothing),
            "Objective.SetText" => i("objective", vec![a.get(0).clone()], Nothing),
            "Talk.Say" => {
                let o = a.get(3);
                let known = ["seconds", "cinematic", "actor"];
                i(
                    "say",
                    vec![
                        a.get(0).clone(),
                        a.get(1).clone(),
                        a.get(2).clone(),
                        option(o, "seconds", &known)?.clone(),
                        option(o, "cinematic", &known)?.clone(),
                        unit_or_nil(option(o, "actor", &known)?)?,
                    ],
                    Nothing,
                )
            }
            "Talk.Speak" => {
                let o = a.get(2);
                let known = ["seconds", "speaker"];
                i(
                    "speak",
                    vec![
                        unit(a.get(0))?,
                        a.get(1).clone(),
                        option(o, "seconds", &known)?.clone(),
                        option(o, "speaker", &known)?.clone(),
                    ],
                    Nothing,
                )
            }
            "Talk.IsBusy" => i("dialogue_busy", vec![], Same),
            "Scene.Play" => {
                let skippable = option(a.get(1), "skippable", &["skippable"])?.clone();
                i("play", vec![a.get(0).clone(), skippable], Nothing)
            }
            "Scene.GetPlaying" => i("playing", vec![], Same),
            "Scene.SetCinematic" => i("cinematic", vec![a.get(0).clone()], Nothing),
            "Scene.Wait" => i("wait", vec![a.get(0).clone()], Nothing),
            "Scene.WaitArrived" => i("wait_arrived", vec![unit(a.get(0))?], Nothing),
            "Scene.WaitFacing" => i("wait_facing", vec![unit_or_nil(a.get(0))?], Nothing),
            "Scene.WaitLine" => i("wait_line", vec![], Nothing),
            "Scene.Begin" => i(
                "begin_scene",
                vec![a.get(0).clone(), a.get(1).clone()],
                Nothing,
            ),
            "Scene.Follow" => i(
                "camera",
                vec![Scalar::String("rts".into()), unit(a.get(0))?],
                Nothing,
            ),
            "Scene.End" => i("end_scene", vec![], Nothing),
            "Camera.To" => i(
                "camera_to",
                vec![a.get(0).clone(), a.get(1).clone()],
                Nothing,
            ),
            "Camera.Shot" => {
                let kind = match a.get(0) {
                    Scalar::String(k) => Scalar::String(k.to_lowercase()),
                    _ => return Err("Takes a kind (Enum.Shot)".into()),
                };
                let Scalar::List(subjects) = a.get(1) else {
                    return Err("Takes a list of subjects".into());
                };
                let mut args = vec![kind];
                for s in subjects {
                    args.push(match s {
                        Scalar::Handle(Handle {
                            kind: Kind::Region,
                            key,
                        }) => Scalar::String(key.clone()),
                        other => unit(other)?,
                    });
                }
                match a.get(2) {
                    Scalar::Nil => {}
                    Scalar::Table(entries) => args.push(Scalar::Table(
                        entries
                            .iter()
                            .map(|(k, v)| match (k.as_str(), v) {
                                ("side", Scalar::String(s)) => {
                                    (k.clone(), Scalar::String(s.to_lowercase()))
                                }
                                _ => (k.clone(), v.clone()),
                            })
                            .collect(),
                    )),
                    other => args.push(other.clone()),
                }
                i("shot", args, Nothing)
            }
            "Camera.Pan" => i(
                "camera_pan",
                vec![a.get(0).clone(), a.get(1).clone(), a.get(2).clone()],
                Nothing,
            ),
            "Camera.Reset" => i(
                "camera_reset",
                vec![a.get(0).clone(), a.get(1).clone(), a.get(2).clone()],
                Nothing,
            ),
            "Camera.FadeOut" => i(
                "fade_out",
                vec![a.get(0).clone(), a.get(1).clone()],
                Nothing,
            ),
            "Camera.FadeIn" => i("fade_in", vec![a.get(0).clone(), a.get(1).clone()], Nothing),
            "Effect.Play" => i(
                "effect_at",
                vec![
                    a.get(0).clone(),
                    a.get(1).clone(),
                    a.get(2).clone(),
                    a.get(3).clone(),
                    a.get(4).clone(),
                ],
                Nothing,
            ),
            "Effect.Light" => {
                let o = a.get(6);
                let known = ["seconds", "height"];
                i(
                    "light_at",
                    vec![
                        a.get(0).clone(),
                        a.get(1).clone(),
                        a.get(2).clone(),
                        a.get(3).clone(),
                        a.get(4).clone(),
                        a.get(5).clone(),
                        option(o, "seconds", &known)?.clone(),
                        option(o, "height", &known)?.clone(),
                    ],
                    Nothing,
                )
            }
            "Effect.Stop" => i("stop_effect", vec![a.get(0).clone()], Nothing),
            "Ai.SetWaves" => i(
                "ai_waves",
                vec![player(a.get(0))?, a.get(1).clone()],
                Nothing,
            ),
            "Ai.AttackNow" => i("ai_attack_now", vec![player(a.get(0))?], Nothing),
            "Ai.SetTarget" => {
                let target = match a.get(1) {
                    Scalar::String(s) => Scalar::String(s.to_lowercase()),
                    raw => Scalar::String(region(raw)?),
                };
                i("ai_target", vec![player(a.get(0))?, target], Nothing)
            }
            "Ai.SetBehaviour" => {
                let Scalar::String(b) = a.get(1) else {
                    return Err("Takes Enum.Behaviour".into());
                };
                i(
                    "ai_behaviour",
                    vec![player(a.get(0))?, Scalar::String(b.to_lowercase())],
                    Nothing,
                )
            }
            "Ai.Wake" => i("ai_wake", vec![player(a.get(0))?], Nothing),
            "Campaign.Get" => i("campaign_get", vec![a.get(0).clone()], Same),
            "Campaign.Set" => i(
                "campaign_set",
                vec![a.get(0).clone(), a.get(1).clone()],
                Nothing,
            ),
            "Campaign.Allow" => i("allow", vec![a.get(0).clone()], Nothing),
            "Campaign.Forbid" => i("forbid", vec![a.get(0).clone()], Nothing),
            _ => Ok(Op::Native),
        }
    }

    /// The player `Match.Win`/`Lose` names: a player, the first player of a team, or
    /// player 1.
    fn winner(&self, raw: &Scalar) -> Result<Scalar, String> {
        match raw {
            Scalar::Nil => Ok(Scalar::Nil),
            Scalar::Handle(Handle {
                kind: Kind::Team, ..
            }) => {
                let team = team_number(raw)?;
                let first = self
                    .script
                    .teams
                    .owners()
                    .iter()
                    .find(|o| self.script.teams.team_of(**o) == Some(team.saturating_sub(1)))
                    .copied()
                    .ok_or("That team has no player in this match")?;
                player(&player_handle(first))
            }
            raw => player(raw),
        }
    }

    /// An operation's answer as the script reads it.
    pub(super) fn answer(&self, ret: Ret, values: Vec<Scalar>) -> Vec<Scalar> {
        let as_player = |v: &Scalar| match v {
            Scalar::Integer(n) => player_handle(Owner::Player((*n - 1) as u8)),
            _ => player_handle(Owner::Nobody),
        };
        match ret {
            Ret::Same => values,
            Ret::Nothing => vec![],
            Ret::First => {
                let mut v = values;
                v.truncate(2);
                v
            }
            Ret::Unit => values
                .into_iter()
                .take(1)
                .map(|v| match v {
                    Scalar::String(s) => unit_handle(s),
                    other => other,
                })
                .collect(),
            Ret::Units => vec![Scalar::List(
                values
                    .into_iter()
                    .filter_map(|v| match v {
                        Scalar::String(s) => Some(unit_handle(s)),
                        _ => None,
                    })
                    .collect(),
            )],
            Ret::Player => values.iter().take(1).map(as_player).collect(),
            Ret::Players => vec![Scalar::List(values.iter().map(as_player).collect())],
            Ret::Team => values
                .into_iter()
                .take(1)
                .map(|v| match v {
                    Scalar::Integer(n) => Scalar::Handle(Handle::new(Kind::Team, n.to_string())),
                    other => other,
                })
                .collect(),
        }
    }

    /// The functions answered here.
    pub(super) fn native(&mut self, name: &str, a: &Args) -> Reply {
        match name {
            "Match.GetTime" => one(Scalar::number(
                f64::from(self.state.tick) / f64::from(TICKS_PER_SECOND),
            )),
            "Match.IsCampaign" => one(Scalar::Boolean(self.state.campaign.is_some())),
            "Player.Get" => {
                let most = f64::from(canopy_content::placement::MAX_PLAYERS);
                let n = number(a.get(0), 1.0, most)? as u8;
                one(player_handle(Owner::Player(n - 1)))
            }
            "Player.None" => one(player_handle(Owner::Nobody)),
            "Player.GetNumber" => one(Scalar::Integer(match owner_of(a.get(0))? {
                Owner::Player(p) => i64::from(p) + 1,
                Owner::Nobody => 0,
            })),
            "Player.IsAlly" | "Player.IsEnemy" => {
                let (x, y) = (owner_of(a.get(0))?, owner_of(a.get(1))?);
                let allied = x == y || self.script.teams.allied(x, y);
                let hostile = matches!(
                    self.script.teams.relation(x, y),
                    crate::teams::Relation::Enemy
                );
                one(Scalar::Boolean(if name == "Player.IsAlly" {
                    allied
                } else {
                    hostile
                }))
            }
            "Player.FindUnits" => {
                let owner = owner_of(a.get(0))?;
                self.find(a.get(1), Some(owner), None)
            }
            "Team.Get" => {
                let n = number(a.get(0), 1.0, 4.0)? as u8;
                one(Scalar::Handle(Handle::new(Kind::Team, n.to_string())))
            }
            "Team.GetNumber" => one(Scalar::Integer(i64::from(team_number(a.get(0))?))),
            "Team.GetPlayers" => {
                let team = team_number(a.get(0))?;
                one(Scalar::List(
                    self.script
                        .teams
                        .owners()
                        .iter()
                        .filter(|o| self.script.teams.team_of(**o) == Some(team.saturating_sub(1)))
                        .map(|o| player_handle(*o))
                        .collect(),
                ))
            }
            "Unit.Get" => {
                let name = text(a.get(0), 120)?;
                let known = self.script.placement(name).is_some()
                    || self.created.iter().any(|p| p.id == name)
                    || entity_by_placement(self.state, name).is_some();
                one(if known {
                    unit_handle(name)
                } else {
                    Scalar::Nil
                })
            }
            "Unit.Find" => self.find(a.get(0), None, None),
            "Unit.IsValid" => {
                let name = unit(a.get(0))?;
                let Scalar::String(name) = name else {
                    unreachable!()
                };
                one(Scalar::Boolean(
                    self.script.placement(&name).is_some()
                        || self.created.iter().any(|p| p.id == name)
                        || entity_by_placement(self.state, &name).is_some(),
                ))
            }
            "Unit.IsHero" | "Unit.IsBuilding" | "Unit.GetName" | "Unit.GetHealth"
            | "Unit.GetMaxHealth" | "Unit.GetMana" => {
                let raw = unit(a.get(0))?;
                let Scalar::String(key) = &raw else {
                    unreachable!("a unit's key")
                };
                if name == "Unit.GetName" {
                    return one(Scalar::String(key.clone()));
                }
                let entity = self.entity(&raw)?.filter(|e| alive(e));
                let definition = match entity {
                    Some(e) => Some(self.catalog.get(e.definition)),
                    None => self.placement(&raw).ok().and_then(|p| self.placed(&p).ok()),
                };
                one(match name {
                    // An image of a hero is no hero to a script (D212).
                    "Unit.IsHero" => Scalar::Boolean(
                        definition.is_some_and(|d| d.is_hero())
                            && entity
                                .is_none_or(|e| crate::abilities::actor::illusion(e).is_none()),
                    ),
                    "Unit.IsBuilding" => {
                        Scalar::Boolean(definition.is_some_and(|d| d.kind == DefKind::Building))
                    }
                    "Unit.GetHealth" => entity
                        .and_then(|e| e.hp)
                        .map_or(Scalar::Nil, |hp| Scalar::Integer(i64::from(hp))),
                    "Unit.GetMaxHealth" => entity.map_or(Scalar::Nil, |e| {
                        Scalar::Integer(i64::from(crate::stats::max_hp(self.catalog, e)))
                    }),
                    _ => entity
                        .and_then(|e| e.caster.as_ref())
                        .map_or(Scalar::Nil, |c| Scalar::Integer(i64::from(c.mana))),
                })
            }
            "Player.SetStock" => {
                let owner = owner_of(a.get(0))?;
                let item = text(a.get(1), 120)?;
                let want = number(a.get(2), 0.0, 1_000_000.0)? as i64;
                let now = self
                    .state
                    .wallets
                    .get(&owner)
                    .and_then(|w| w.get(item))
                    .copied()
                    .map_or(0, i64::from);
                let reply = self.dispatch(
                    "give_stock",
                    vec![
                        player(a.get(0))?,
                        a.get(1).clone(),
                        Scalar::Integer(want - now),
                    ],
                )?;
                Ok(reply)
            }
            "Player.IsComputer" => {
                let Owner::Player(p) = owner_of(a.get(0))? else {
                    return one(Scalar::Boolean(false));
                };
                one(Scalar::Boolean(
                    self.state.ai.iter().any(|m| m.player == p)
                        || self.state.campaign_ai.iter().any(|m| m.player == p),
                ))
            }
            "Unit.IsItem" => {
                let raw = unit(a.get(0))?;
                let definition = match self.entity(&raw)? {
                    Some(e) => Some(self.catalog.get(e.definition)),
                    None => self.placement(&raw).ok().and_then(|p| self.placed(&p).ok()),
                };
                one(Scalar::Boolean(
                    definition.is_some_and(|d| d.kind == DefKind::Item),
                ))
            }
            "Unit.GetInfo" => {
                let raw = unit(a.get(0))?;
                let Scalar::String(key) = &raw else {
                    unreachable!("a unit's key")
                };
                let Some(e) = self.entity(&raw)?.filter(|e| alive(e)) else {
                    return one(Scalar::Nil);
                };
                let d = self.catalog.get(e.definition);
                let stats = crate::stats::Stats::of(
                    self.catalog,
                    e,
                    crate::stats::research(self.state, e.owner),
                );
                let (x, y) = cell(e);
                let opt = |v: Option<u32>| v.map_or(Scalar::Nil, |v| Scalar::Integer(i64::from(v)));
                one(Scalar::table(vec![
                    ("name".into(), Scalar::String(key.clone())),
                    ("definition".into(), Scalar::String(d.id.to_string())),
                    ("owner".into(), player_handle(e.owner)),
                    ("health".into(), opt(e.hp)),
                    ("maxHealth".into(), Scalar::Integer(i64::from(stats.max_hp))),
                    ("mana".into(), opt(e.caster.as_ref().map(|c| c.mana))),
                    ("maxMana".into(), Scalar::Integer(i64::from(stats.max_mana))),
                    (
                        "level".into(),
                        if e.progression.is_some() {
                            Scalar::Integer(i64::from(stats.level))
                        } else {
                            Scalar::Nil
                        },
                    ),
                    ("hero".into(), Scalar::Boolean(d.is_hero())),
                    (
                        "building".into(),
                        Scalar::Boolean(d.kind == DefKind::Building),
                    ),
                    ("x".into(), Scalar::number(x)),
                    ("y".into(), Scalar::number(y)),
                    (
                        "facing".into(),
                        Scalar::number(f64::from(e.rotation) / 1000.0),
                    ),
                ]))
            }
            "Unit.SetHealth" | "Unit.Heal" | "Unit.SetMana" => {
                let raw = unit(a.get(0))?;
                let amount = number(a.get(1), 0.0, 1_000_000.0)? as u32;
                let Some(e) = self.entity(&raw)?.filter(|e| alive(e)) else {
                    return none();
                };
                let (hp, mana) = match name {
                    "Unit.SetHealth" => (Some(amount), None),
                    "Unit.Heal" => (Some(e.hp.unwrap_or(0).saturating_add(amount)), None),
                    _ => (None, Some(amount)),
                };
                self.effects.push(crate::mission::MissionEffect::Pools {
                    target: e.id,
                    hp,
                    mana,
                });
                none()
            }
            "Unit.GetFacing" => {
                let raw = unit(a.get(0))?;
                one(self.entity(&raw)?.map_or(Scalar::Nil, |e| {
                    Scalar::number(f64::from(e.rotation) / 1000.0)
                }))
            }
            "Unit.SetFacing" => {
                let raw = unit(a.get(0))?;
                let degrees = number(a.get(1), -3600.0, 3600.0)?;
                let Scalar::String(key) = &raw else {
                    unreachable!("a unit's key")
                };
                if self
                    .entity(&raw)?
                    .filter(|e| alive(e) && e.unit.is_some())
                    .is_none()
                {
                    return none();
                }
                self.effects.push(crate::mission::MissionEffect::Rotate {
                    placement: key.clone(),
                    rotation: (degrees * 1000.0).round() as i32,
                });
                none()
            }
            "Unit.AddExperience" => {
                let raw = unit(a.get(0))?;
                let amount = number(a.get(1), 0.0, 1_000_000.0)? as u32;
                if let Some(e) = self
                    .entity(&raw)?
                    .filter(|e| alive(e) && e.progression.is_some())
                {
                    self.effects
                        .push(crate::mission::MissionEffect::Experience {
                            target: e.id,
                            amount,
                        });
                }
                none()
            }
            "Unit.FindNearest" => {
                let x = number(a.get(0), -1e6, 1e6)?;
                let y = number(a.get(1), -1e6, 1e6)?;
                let found = self.find(a.get(2), None, None)?;
                let Some(Scalar::List(units)) = found.into_iter().next() else {
                    return one(Scalar::Nil);
                };
                let nearest = units
                    .into_iter()
                    .filter_map(|u| {
                        let Scalar::Handle(h) = &u else { return None };
                        let e = entity_by_placement(self.state, &h.key)?;
                        let (ex, ey) = cell(e);
                        Some(((ex - x).powi(2) + (ey - y).powi(2), e.id, u))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                one(nearest.map_or(Scalar::Nil, |(_, _, u)| u))
            }
            "Sound.Play" | "Sound.SetMusic" | "Minimap.Ping" | "FloatingText.Show" => {
                self.cue(name, a)
            }
            "UI.Show" | "UI.Hide" | "UI.SetText" | "UI.SetValue" | "UI.SetImage"
            | "UI.SetVisible" | "UI.SetEnabled" | "UI.SetList" | "UI.Bind" => {
                self.interface(name, a)
            }
            "Camera.Focus" | "Selection.Set" => {
                use crate::mission::cinema::{Cue, CueKind};
                let audience = self.audience(a.get(0))?;
                if audience.is_empty() {
                    return Err("Takes a Player, a Team or a list of players".into());
                }
                let kind = if name == "Camera.Focus" {
                    let cell = f64::from(crate::entity::Milli::CELL);
                    CueKind::Look {
                        at: crate::entity::Milli {
                            x: (self.coordinate(a.get(1))? * cell) as i32,
                            y: (self.coordinate(a.get(2))? * cell) as i32,
                        },
                    }
                } else {
                    let Scalar::List(list) = a.get(1) else {
                        return Err("Takes a list of units".into());
                    };
                    let mut units = Vec::new();
                    for raw in list.iter().take(crate::action::MAX_ACTORS) {
                        units.push(self.living(raw)?.id.0);
                    }
                    CueKind::Select { units }
                };
                if self.skipping() {
                    return none();
                }
                let cinema = &mut self.draft.cinema;
                cinema.cues_sent += 1;
                cinema.cues.push(Cue {
                    id: cinema.cues_sent,
                    start: self.state.tick,
                    audience,
                    kind,
                });
                none()
            }
            "Player.AddResearch" | "Player.RemoveResearch" | "Player.HasResearch" => {
                let owner = owner_of(a.get(0))?;
                let id = text(a.get(1), 120)?;
                let Some((research, _)) = self.catalog.content.rules.research.get_key_value(id)
                else {
                    return Err(format!("No research {id}"));
                };
                let research = research.clone();
                if name == "Player.HasResearch" {
                    return one(Scalar::Boolean(
                        self.state.economy.researched(owner).contains(&research),
                    ));
                }
                self.effects.push(crate::mission::MissionEffect::Research {
                    owner,
                    research,
                    add: name == "Player.AddResearch",
                });
                none()
            }
            "Player.SetAlliance" | "Player.ShareVision" => {
                let (Owner::Player(p), Owner::Player(q)) =
                    (owner_of(a.get(0))?, owner_of(a.get(1))?)
                else {
                    return Err("Takes two players".into());
                };
                if p == q {
                    return Err("Takes two different players".into());
                }
                let effect = if name == "Player.ShareVision" {
                    let Scalar::Boolean(on) = *a.get(2) else {
                        return Err("Takes true or false".into());
                    };
                    crate::mission::MissionEffect::ShareVision {
                        giver: p,
                        receiver: q,
                        on,
                    }
                } else {
                    let allied = match a.get(2) {
                        Scalar::String(s) if s == "Ally" => Some(true),
                        Scalar::String(s) if s == "Enemy" => Some(false),
                        Scalar::String(s) if s == "Team" => None,
                        _ => return Err("Takes Enum.Alliance.Ally, Enemy or Team".into()),
                    };
                    crate::mission::MissionEffect::Alliance { a: p, b: q, allied }
                };
                self.effects.push(effect);
                none()
            }
            "Player.GetAlliance" => {
                let (x, y) = (owner_of(a.get(0))?, owner_of(a.get(1))?);
                use crate::teams::Relation;
                // This run's own changes first, then the match's.
                let pending = self.effects.iter().rev().find_map(|e| match e {
                    crate::mission::MissionEffect::Alliance { a, b, allied }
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
                    Some(None) => self.script.teams.clone().with_alliances(&[]).relation(x, y),
                    None => self.script.teams.relation(x, y),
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
            "Doodad.Get" => {
                let id = text(a.get(0), 120)?;
                one(if self.script.doodads.contains_key(id) {
                    Scalar::Handle(Handle::new(Kind::Doodad, id))
                } else {
                    Scalar::Nil
                })
            }
            "Doodad.Find" => {
                let known = ["near", "assets", "limit"];
                let near = option(a.get(0), "near", &known)?;
                let near = match near {
                    Scalar::Nil => None,
                    raw => Some((
                        number(raw.field("x"), -1e6, 1e6)?,
                        number(raw.field("y"), -1e6, 1e6)?,
                        number(raw.field("radius"), 0.0, 4096.0)?,
                    )),
                };
                let assets: Vec<String> = match option(a.get(0), "assets", &known)? {
                    Scalar::Nil => Vec::new(),
                    Scalar::List(list) => list
                        .iter()
                        .map(|s| text(s, 120).map(str::to_string))
                        .collect::<Result<_, _>>()?,
                    raw => vec![text(raw, 120)?.to_string()],
                };
                let limit = match option(a.get(0), "limit", &known)? {
                    Scalar::Nil => MOST_FOUND,
                    raw => number(raw, 1.0, MOST_FOUND as f64)? as usize,
                };
                let mut found: Vec<(f64, &String)> = self
                    .script
                    .doodads
                    .iter()
                    .filter(|(_, d)| assets.is_empty() || assets.contains(&d.asset))
                    .filter_map(|(id, d)| match near {
                        None => Some((0.0, id)),
                        Some((x, y, r)) => {
                            let dist = ((d.x - x).powi(2) + (d.y - y).powi(2)).sqrt();
                            (dist <= r).then_some((dist, id))
                        }
                    })
                    .collect();
                found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
                one(Scalar::List(
                    found
                        .into_iter()
                        .take(limit)
                        .map(|(_, id)| Scalar::Handle(Handle::new(Kind::Doodad, id.clone())))
                        .collect(),
                ))
            }
            "Doodad.GetPosition" | "Doodad.GetAsset" | "Doodad.IsVisible" | "Doodad.SetVisible" => {
                let id = match a.get(0) {
                    Scalar::Handle(Handle {
                        kind: Kind::Doodad,
                        key,
                    }) => key.clone(),
                    _ => return Err("Expected a Doodad".into()),
                };
                let d = self
                    .script
                    .doodads
                    .get(&id)
                    .ok_or_else(|| format!("No doodad {id}"))?;
                // This run's own changes first, then the match's.
                let hidden = self
                    .effects
                    .iter()
                    .rev()
                    .find_map(|e| match e {
                        crate::mission::MissionEffect::Doodad { id: i, visible } if *i == id => {
                            Some(!visible)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| self.state.hidden_doodads.contains(&id));
                match name {
                    "Doodad.GetPosition" => Ok(vec![Scalar::number(d.x), Scalar::number(d.y)]),
                    "Doodad.GetAsset" => one(Scalar::String(d.asset.clone())),
                    "Doodad.IsVisible" => one(Scalar::Boolean(!hidden)),
                    _ => {
                        let Scalar::Boolean(visible) = *a.get(1) else {
                            return Err("Takes true or false".into());
                        };
                        self.effects
                            .push(crate::mission::MissionEffect::Doodad { id, visible });
                        none()
                    }
                }
            }
            "Vision.Reveal" => {
                let players = match a.get(0) {
                    Scalar::String(s) if s == "All" => self
                        .script
                        .teams
                        .owners()
                        .iter()
                        .filter_map(|o| match o {
                            Owner::Player(p) => Some(*p),
                            Owner::Nobody => None,
                        })
                        .collect(),
                    raw => self.audience(raw)?,
                };
                if players.is_empty() {
                    return Err("Reveals to Enum.Audience.All, a Player, a Team or a list".into());
                }
                let cell = f64::from(crate::entity::Milli::CELL);
                let x = self.coordinate(a.get(1))?;
                let y = self.coordinate(a.get(2))?;
                let radius = number(a.get(3), 0.5, 64.0)?;
                let ticks = seconds_to_ticks(a.get(4))?;
                let known = ["detect", "terrain"];
                let flag = |raw: &Scalar| matches!(raw, Scalar::Boolean(true));
                let detect = flag(option(a.get(5), "detect", &known)?);
                let ignore_terrain = !matches!(
                    option(a.get(5), "terrain", &known)?,
                    Scalar::Nil | Scalar::Boolean(true)
                );
                self.effects.push(crate::mission::MissionEffect::Reveal {
                    players,
                    point: crate::entity::Milli {
                        x: (x * cell) as i32,
                        y: (y * cell) as i32,
                    },
                    radius: (radius * cell) as u32,
                    ticks,
                    detect,
                    ignore_terrain,
                });
                none()
            }
            "Unit.GetAbilities" => {
                let e = self.living(a.get(0))?;
                let Some(policy) = self.catalog.spells.caster(e.definition) else {
                    return one(Scalar::List(Vec::new()));
                };
                let tick = self.state.tick;
                let list = policy
                    .bindings
                    .iter()
                    .enumerate()
                    .map(|(i, b)| {
                        let caster = e.caster.as_ref();
                        let rank = caster.and_then(|c| c.ranks.get(i).copied()).unwrap_or(0);
                        let ready = caster
                            .and_then(|c| c.cooldowns.get(&b.ability).copied())
                            .unwrap_or(0);
                        let id =
                            &self.catalog.content.abilities.abilities[usize::from(b.ability.0)].id;
                        Scalar::Table(vec![
                            ("ability".into(), Scalar::String(id.to_string())),
                            ("binding".into(), Scalar::String(b.id.clone())),
                            (
                                "cooldown".into(),
                                Scalar::number(
                                    f64::from(ready.saturating_sub(tick))
                                        / f64::from(TICKS_PER_SECOND),
                                ),
                            ),
                            ("rank".into(), Scalar::Integer(i64::from(rank))),
                        ])
                    })
                    .collect();
                one(Scalar::List(list))
            }
            "Unit.IssueCast" | "Unit.GetAbilityRank" | "Unit.SetAbilityRank" => {
                self.abilities(name, a)
            }
            "Unit.GetCooldown" | "Unit.ResetCooldown" | "Unit.AddStatus" | "Unit.RemoveStatus"
            | "Unit.HasStatus" => self.statuses(name, a),
            "Unit.SetBonus" => {
                let e = self.living(a.get(0))?;
                const KNOWN: [&str; 9] = [
                    "maxHealth",
                    "maxMana",
                    "damage",
                    "armor",
                    "healthRegen",
                    "manaRegen",
                    "attackSpeed",
                    "moveSpeed",
                    "damagePercent",
                ];
                let raw = a.get(1);
                let field = |name: &str, min: f64, max: f64| -> Result<f64, String> {
                    match option(raw, name, &KNOWN)? {
                        Scalar::Nil => Ok(0.0),
                        v => number(v, min, max),
                    }
                };
                let whole = |name: &str, min: f64, max: f64| -> Result<i64, String> {
                    Ok(field(name, min, max)?.round() as i64)
                };
                let bonus = crate::mission::unit::ScriptBonus {
                    max_hp: whole("maxHealth", -100_000.0, 100_000.0)?,
                    max_mana: whole("maxMana", -100_000.0, 100_000.0)?,
                    damage: whole("damage", -10_000.0, 10_000.0)?,
                    armor: whole("armor", -1_000.0, 1_000.0)?,
                    health_regen: field("healthRegen", -1_000.0, 1_000.0)?,
                    mana_regen: field("manaRegen", -1_000.0, 1_000.0)?,
                    attack_speed_permille: (field("attackSpeed", -100.0, 1_000.0)? * 10.0).round()
                        as i64,
                    move_speed_permille: (field("moveSpeed", -100.0, 1_000.0)? * 10.0).round()
                        as i64,
                    damage_permille: (field("damagePercent", -100.0, 1_000.0)? * 10.0).round()
                        as i64,
                };
                self.effects.push(crate::mission::MissionEffect::Bonus {
                    target: e.id,
                    bonus,
                });
                none()
            }
            "Unit.SetStat" => {
                let e = self.living(a.get(0))?;
                let stat = text(a.get(1), 64)?.to_string();
                if !self.script.mission.stats.iter().any(|s| s.id == stat) {
                    return Err(format!("The map declares no stat {stat} (mission.stats)"));
                }
                let value = match a.get(2) {
                    Scalar::Nil => None,
                    raw => {
                        let value = number(raw, -1_000_000.0, 1_000_000.0)?.round() as i32;
                        let bonus = match a.get(3) {
                            Scalar::Nil => 0,
                            raw => number(raw, -1_000_000.0, 1_000_000.0)?.round() as i32,
                        };
                        Some((value, bonus))
                    }
                };
                self.effects.push(crate::mission::MissionEffect::Stat {
                    target: e.id,
                    stat,
                    value,
                });
                none()
            }
            "Unit.GetItemCharges" | "Unit.SetItemCharges" => {
                let raw = unit(a.get(0))?;
                let item = text(a.get(1), 120)?;
                let Some(entity) = self.inventory(&raw)? else {
                    return Err("The unit carries no items".into());
                };
                let Some(slot) = self.equipment[&entity]
                    .iter()
                    .position(|s| s.as_ref().is_some_and(|id| id.as_str() == item))
                else {
                    return Err(format!("The unit carries no {item}"));
                };
                if name == "Unit.GetItemCharges" {
                    let charges = self
                        .state
                        .entities
                        .get(entity)
                        .and_then(|e| e.equipment.as_ref())
                        .and_then(|q| q.runtime.get(slot).cloned().flatten())
                        .and_then(|r| r.charges);
                    return one(charges.map_or(Scalar::Nil, |c| Scalar::Integer(i64::from(c))));
                }
                let charges = match a.get(2) {
                    Scalar::Nil => None,
                    raw => Some(number(raw, 0.0, 9999.0)? as u32),
                };
                self.effects
                    .push(crate::mission::MissionEffect::ItemCharges {
                        hero: entity,
                        slot,
                        charges,
                    });
                none()
            }
            "Unit.GetWareStock" | "Unit.SetWareStock" => {
                let e = self.living(a.get(0))?;
                let item = text(a.get(1), 120)?;
                let Some(shop) = e.shop.as_ref() else {
                    return Err("The unit is not a shop".into());
                };
                let Some(stall) = shop
                    .stalls
                    .iter()
                    .position(|s| s.ware.item.as_str() == item)
                else {
                    return Err(format!("The shop sells no {item}"));
                };
                if name == "Unit.GetWareStock" {
                    return one(Scalar::Integer(i64::from(shop.stalls[stall].stock)));
                }
                let count = number(a.get(2), 0.0, 999.0)? as u32;
                self.effects.push(crate::mission::MissionEffect::WareStock {
                    shop: e.id,
                    stall,
                    count,
                });
                none()
            }
            "Unit.GetItems" => {
                let raw = unit(a.get(0))?;
                let Some(entity) = self.inventory(&raw)? else {
                    return one(Scalar::List(Vec::new()));
                };
                one(Scalar::List(
                    self.equipment[&entity]
                        .iter()
                        .flatten()
                        .map(|id| Scalar::String(id.to_string()))
                        .collect(),
                ))
            }
            "Unit.IsTurning" => one(Scalar::Boolean(match a.get(0) {
                Scalar::Nil => !self.draft.facing.is_empty(),
                raw => {
                    let Scalar::String(name) = unit(raw)? else {
                        unreachable!("a unit's key")
                    };
                    self.draft.facing.iter().any(|f| f.placement == name)
                }
            })),
            "Region.Get" => {
                let id = text(a.get(0), 120)?;
                one(if self.script.region(id).is_some() {
                    Scalar::Handle(Handle::new(Kind::Region, id))
                } else {
                    Scalar::Nil
                })
            }
            "Region.GetId" => one(Scalar::String(region(a.get(0))?)),
            "Region.GetRadius" => {
                let id = region(a.get(0))?;
                let r = self.script.region(&id).ok_or("Unknown region")?;
                one(Scalar::Number(r.radius))
            }
            "Region.Contains" => {
                let id = region(a.get(0))?;
                let r = self.script.region(&id).ok_or("Unknown region")?;
                let x = number(a.get(1), -1e6, 1e6)?;
                let y = number(a.get(2), -1e6, 1e6)?;
                let (dx, dy) = (x - f64::from(r.x), y - f64::from(r.y));
                one(Scalar::Boolean(dx * dx + dy * dy <= r.radius * r.radius))
            }
            "Region.FindUnits" => {
                let id = region(a.get(0))?;
                self.find(a.get(1), None, Some(id))
            }
            "Timer.After" | "Timer.Every" => {
                let ticks = seconds_to_ticks(a.get(0))?;
                let timer_name = text(a.get(1), 120)?.to_string();
                let data = a.get(2).clone();
                if count_entries(&data) > STORE_ENTRIES {
                    return Err(format!(
                        "A timer's data holds at most {STORE_ENTRIES} entries"
                    ));
                }
                self.draft.timers.retain(|t| t.name != timer_name);
                if self.draft.timers.len() >= MAX_TIMERS {
                    return Err(format!("A script runs at most {MAX_TIMERS} timers"));
                }
                self.draft.timers_made += 1;
                self.draft.timers.push(TimerState {
                    name: timer_name.clone(),
                    due: self.state.tick + ticks,
                    every: (name == "Timer.Every").then_some(ticks),
                    data,
                    made: self.draft.timers_made,
                });
                one(Scalar::Handle(Handle::new(Kind::Timer, timer_name)))
            }
            "Timer.Get" => {
                let timer_name = text(a.get(0), 120)?;
                one(if self.draft.timers.iter().any(|t| t.name == timer_name) {
                    Scalar::Handle(Handle::new(Kind::Timer, timer_name))
                } else {
                    Scalar::Nil
                })
            }
            "Timer.GetName" => one(Scalar::String(self.timer(a.get(0))?)),
            "Timer.GetRemaining" => {
                let timer_name = self.timer(a.get(0))?;
                one(
                    match self.draft.timers.iter().find(|t| t.name == timer_name) {
                        Some(t) => Scalar::number(
                            f64::from(t.due.saturating_sub(self.state.tick))
                                / f64::from(TICKS_PER_SECOND),
                        ),
                        None => Scalar::Nil,
                    },
                )
            }
            "Timer.Cancel" => {
                let timer_name = self.timer(a.get(0))?;
                self.draft.timers.retain(|t| t.name != timer_name);
                none()
            }
            "Event.Raise" => {
                let event_name = text(a.get(0), 120)?.to_string();
                let data = a.get(1).clone();
                if count_entries(&data) > STORE_ENTRIES {
                    return Err(format!(
                        "An event's data holds at most {STORE_ENTRIES} entries"
                    ));
                }
                crate::mission::push_event(
                    &mut self.draft,
                    MapEvent::Raised {
                        name: event_name,
                        data,
                    },
                );
                none()
            }
            "Store.Get" => {
                let key = text(a.get(0), 120)?;
                one(self.draft.store.get(key).cloned().unwrap_or(Scalar::Nil))
            }
            "Store.Set" => {
                let key = text(a.get(0), 120)?.to_string();
                let value = a.get(1).clone();
                if value.is_nil() {
                    self.draft.store.remove(&key);
                    return none();
                }
                if count_entries(&value) > STORE_ENTRIES {
                    return Err(format!(
                        "A stored value holds at most {STORE_ENTRIES} entries"
                    ));
                }
                if !self.draft.store.contains_key(&key) && self.draft.store.len() >= MAX_STORE {
                    return Err(format!("The store holds at most {MAX_STORE} keys"));
                }
                self.draft.store.insert(key, value);
                none()
            }
            "Match.SetRewardRates" => {
                let gold = number(a.get(0), 0.0, 1000.0)?;
                let experience = number(a.get(1), 0.0, 1000.0)?;
                self.effects
                    .push(crate::mission::MissionEffect::RewardRates(
                        crate::state::RewardRates {
                            bounty_permille: (gold * 10.0).round() as u32,
                            experience_permille: (experience * 10.0).round() as u32,
                        },
                    ));
                none()
            }
            "Match.GetOption" => {
                let key = text(a.get(0), 64)?;
                one(self
                    .draft
                    .options
                    .get(key)
                    .map_or(Scalar::Nil, |v| Scalar::String(v.clone())))
            }
            "PersistentStore.Get" => {
                let slot = self.store_player(a.get(0))?;
                let key = text(a.get(1), 120)?;
                one(self
                    .draft
                    .persistent
                    .get(&slot)
                    .and_then(|s| s.entries.get(key))
                    .cloned()
                    .unwrap_or(Scalar::Nil))
            }
            "PersistentStore.GetKeys" => {
                let slot = self.store_player(a.get(0))?;
                let keys = self.draft.persistent.get(&slot).map(|s| {
                    s.entries
                        .keys()
                        .map(|k| Scalar::String(k.clone()))
                        .collect::<Vec<_>>()
                });
                one(Scalar::List(keys.unwrap_or_default()))
            }
            "PersistentStore.IsAvailable" => {
                let slot = self.store_player(a.get(0))?;
                one(Scalar::Boolean(
                    self.draft.persistent.get(&slot).is_some_and(|s| s.loaded),
                ))
            }
            "PersistentStore.Set" => {
                let slot = self.store_player(a.get(0))?;
                let key = text(a.get(1), 120)?.to_string();
                let value = a.get(2).clone();
                let store = self.draft.persistent.entry(slot).or_default();
                if value.is_nil() {
                    store.entries.remove(&key);
                    return none();
                }
                if !super::persistent_valid(&value) {
                    return Err(
                        "Keeps numbers, text, booleans, lists and tables of them: never handles"
                            .into(),
                    );
                }
                if count_entries(&value) > STORE_ENTRIES {
                    return Err(format!(
                        "A stored value holds at most {STORE_ENTRIES} entries"
                    ));
                }
                if !store.entries.contains_key(&key)
                    && store.entries.len() >= crate::mission::state::MAX_PERSISTENT
                {
                    return Err(format!(
                        "A player's persistent store holds at most {} keys",
                        crate::mission::state::MAX_PERSISTENT
                    ));
                }
                store.entries.insert(key, value);
                none()
            }
            "Rng.Integer" => {
                let low = number(a.get(0), -1e9, 1e9)? as i64;
                let high = number(a.get(1), -1e9, 1e9)? as i64;
                if high < low {
                    return Err("Needs low ≤ high".into());
                }
                let span = (high - low + 1) as u64;
                one(Scalar::Integer(low + (self.random() % span) as i64))
            }
            "Rng.Number" => one(Scalar::Number(
                (self.random() >> 11) as f64 / (1u64 << 53) as f64,
            )),
            "Rng.Pick" => {
                let Scalar::List(items) = a.get(0) else {
                    return Err("Takes a list".into());
                };
                if items.is_empty() {
                    return none();
                }
                let index = (self.random() % items.len() as u64) as usize;
                one(items[index].clone())
            }
            "Objective.GetState" => {
                let id = text(a.get(0), 120)?;
                one(match self.draft.objective_states.get(id) {
                    Some(ObjectiveState::Active) => Scalar::String("Active".into()),
                    Some(ObjectiveState::Completed) => Scalar::String("Completed".into()),
                    Some(ObjectiveState::Failed) => Scalar::String("Failed".into()),
                    None => Scalar::Nil,
                })
            }
            _ => Err(format!("Unknown function {name}")),
        }
    }

    /// A cue for an audience (`Sound`, `Minimap`, `FloatingText`); a skipped scene sends
    /// none.
    fn cue(&mut self, name: &str, a: &Args) -> Reply {
        use crate::mission::cinema::{Cue, CueKind};
        let (options, known): (&Scalar, &[&str]) = match name {
            "Sound.Play" => (a.get(1), &["players", "x", "y"]),
            "Sound.SetMusic" => (a.get(1), &["players"]),
            "Minimap.Ping" => (a.get(2), &["players", "colour"]),
            _ => (a.get(3), &["players", "colour"]),
        };
        let audience = self.audience(option(options, "players", known)?)?;
        let colour = match option(options, "colour", known)? {
            Scalar::Nil => [255, 255, 255],
            Scalar::String(c) => {
                crate::mission::cinema::color(c).ok_or("A colour is white, black or #rrggbb")?
            }
            _ => return Err("A colour is white, black or #rrggbb".into()),
        };
        let point = |x: &Scalar, y: &Scalar| -> Result<crate::entity::Milli, String> {
            let x = number(x, -1e6, 1e6)?;
            let y = number(y, -1e6, 1e6)?;
            Ok(crate::entity::Milli {
                x: (x * f64::from(crate::entity::Milli::CELL)).round() as i32,
                y: (y * f64::from(crate::entity::Milli::CELL)).round() as i32,
            })
        };
        let sound = |raw: &Scalar| -> Result<String, String> {
            let id = text(raw, 120)?;
            if self.catalog.content.sounds.get(id).is_none() {
                return Err(format!("Unknown sound: {id}"));
            }
            Ok(id.to_string())
        };
        let kind = match name {
            "Sound.Play" => CueKind::Sound {
                sound: sound(a.get(0))?,
                at: match (option(options, "x", known)?, option(options, "y", known)?) {
                    (Scalar::Nil, Scalar::Nil) => None,
                    (x, y) => Some(point(x, y)?),
                },
            },
            "Sound.SetMusic" => CueKind::Music {
                sound: sound(a.get(0))?,
            },
            "Minimap.Ping" => CueKind::Ping {
                at: point(a.get(0), a.get(1))?,
                color: colour,
            },
            _ => CueKind::Text {
                at: point(a.get(0), a.get(1))?,
                text: match a.get(2) {
                    Scalar::Integer(n) => n.to_string(),
                    Scalar::Number(n) => format!("{}", n.round()),
                    raw => text(raw, 120)?.to_string(),
                },
                color: colour,
            },
        };
        if self.skipping() {
            return none();
        }
        let cinema = &mut self.draft.cinema;
        cinema.cues_sent += 1;
        cinema.cues.push(Cue {
            id: cinema.cues_sent,
            start: self.state.tick,
            audience,
            kind,
        });
        none()
    }

    /// A setting of the map's interface for an audience (`UI`).
    fn interface(&mut self, name: &str, a: &Args) -> Reply {
        use crate::mission::ui::{Field, MAX_ITEMS, MAX_PATH, Setting};
        let audience = match a.get(0) {
            Scalar::String(s) if s == "All" => Vec::new(),
            raw => {
                let players = self.audience(raw)?;
                if players.is_empty() {
                    return Err(
                        "An audience is Enum.Audience.All, a Player, a Team or a list of players"
                            .into(),
                    );
                }
                players
            }
        };
        let path = text(a.get(1), MAX_PATH)?.to_string();
        if path.starts_with('/') || path.ends_with('/') || path.contains("//") {
            return Err(format!("Not a node path: {path}"));
        }
        let flag = |raw: &Scalar| match raw {
            Scalar::Boolean(b) => Ok(Scalar::Boolean(*b)),
            _ => Err("Expected true or false".to_string()),
        };
        let (field, value) = match name {
            "UI.Show" => (Field::Shown, Scalar::Boolean(true)),
            "UI.Hide" => (Field::Shown, Scalar::Boolean(false)),
            "UI.SetText" => (Field::Text, self.words(a.get(2), a.get(3))?),
            "UI.SetValue" => (Field::Value, Scalar::number(number(a.get(2), 0.0, 1.0)?)),
            "UI.SetImage" => (Field::Image, Scalar::String(self.image(a.get(2))?)),
            "UI.SetVisible" => (Field::Visible, flag(a.get(2))?),
            "UI.SetEnabled" => (Field::Enabled, flag(a.get(2))?),
            "UI.SetList" => {
                let Scalar::List(items) = a.get(2) else {
                    return Err("Takes a list of entries".into());
                };
                if items.len() > MAX_ITEMS {
                    return Err(format!("A list shows at most {MAX_ITEMS} entries"));
                }
                let mut entries = Vec::new();
                for item in items {
                    let Scalar::Table(fields) = item else {
                        return Err("Each entry is a table of its children's values".into());
                    };
                    let mut entry = Vec::new();
                    for (child, value) in fields {
                        let value = match value {
                            Scalar::String(_) | Scalar::Integer(_) | Scalar::Number(_) => {
                                self.words(value, &Scalar::Nil)?
                            }
                            Scalar::Table(parts) => {
                                let known = ["text", "image", "value", "visible", "enabled"];
                                let _ = option(value, "text", &known)?;
                                let mut out = Vec::new();
                                for (k, v) in parts {
                                    out.push(match (k.as_str(), v) {
                                        ("image", Scalar::Nil) => continue,
                                        ("image", raw) => {
                                            (k.clone(), Scalar::String(self.image(raw)?))
                                        }
                                        ("text", raw) => {
                                            (k.clone(), self.words(raw, &Scalar::Nil)?)
                                        }
                                        _ => (k.clone(), v.clone()),
                                    });
                                }
                                Scalar::Table(out)
                            }
                            // The entry's own state (`enabled = false`, `visible = true`).
                            Scalar::Boolean(_)
                                if matches!(child.as_str(), "enabled" | "visible") =>
                            {
                                value.clone()
                            }
                            _ => {
                                return Err(format!(
                                    "{child}: a text, a number or a table (or the entry's own enabled or visible)"
                                ));
                            }
                        };
                        entry.push((child.clone(), value));
                    }
                    entries.push(Scalar::Table(entry));
                }
                (Field::List, Scalar::List(entries))
            }
            _ => (Field::Bind, self.binding(a.get(2))?),
        };
        if count_entries(&value) > STORE_ENTRIES {
            return Err(format!("A setting holds at most {STORE_ENTRIES} entries"));
        }
        self.draft.ui.set(Setting {
            path,
            field,
            audience,
            value,
        });
        none()
    }

    /// An image for the interface: an asset, or a content id (its icon).
    fn image(&self, raw: &Scalar) -> Result<String, String> {
        let id = text(raw, 160)?;
        let asset = self.definition(id).map_or(id, |d| d.icon.as_str());
        if self.catalog.content.image_path(asset).is_none() {
            return Err(format!("No image: {id}"));
        }
        Ok(asset.to_string())
    }

    /// Text for the interface: a key (with arguments by name) or plain words, a number.
    fn words(&self, raw: &Scalar, args: &Scalar) -> Result<Scalar, String> {
        let words = match raw {
            Scalar::Integer(n) => return Ok(Scalar::String(n.to_string())),
            Scalar::Number(n) => return Ok(Scalar::String(format!("{n}"))),
            raw => text(raw, 2000)?,
        };
        let Scalar::Table(entries) = args else {
            if !args.is_nil() && *args != Scalar::List(Vec::new()) {
                return Err("Text arguments are a table of named values".into());
            }
            return Ok(Scalar::String(words.to_string()));
        };
        let mut message = canopy_content::text::Message::new(words);
        for (name, value) in entries {
            message = match value {
                Scalar::Integer(n) => message.with(name, *n as f64),
                Scalar::Number(n) => message.with(name, *n),
                Scalar::String(s) if self.catalog.find(s).is_some() => {
                    message.with(name, canopy_content::text::MessageArg::Name(s.clone()))
                }
                Scalar::String(s) => message.with(name, s.as_str()),
                _ => return Err(format!("Argument {name} is a number or text")),
            };
        }
        Ok(Scalar::String(message.encode()))
    }

    /// What a binding names, checked: `{unit = U, stat = "health"|"mana"}`,
    /// `{player = P, stock = item}`, `{timer = name}`, `{store = key}`, `{clock = true}`.
    fn binding(&self, raw: &Scalar) -> Result<Scalar, String> {
        let known = ["unit", "stat", "player", "stock", "timer", "store", "clock"];
        let get = |k: &str| option(raw, k, &known);
        if !matches!(raw, Scalar::Table(_)) {
            return Err("A binding is a table: {unit = u, stat = \"health\"}, {player = p, stock = id}, {timer = name}, {store = key} or {clock = true}".into());
        }
        let ok = if !get("unit")?.is_nil() {
            unit(get("unit")?)?;
            matches!(get("stat")?, Scalar::String(s) if s == "health" || s == "mana")
        } else if !get("player")?.is_nil() {
            owner_of(get("player")?)?;
            let id = text(get("stock")?, 120)?;
            self.definition(id)
                .is_some_and(|d| d.kind == DefKind::Item && d.currency == Some(true))
        } else if !get("timer")?.is_nil() {
            text(get("timer")?, 120).is_ok()
        } else if !get("store")?.is_nil() {
            text(get("store")?, 120).is_ok()
        } else {
            matches!(get("clock")?, Scalar::Boolean(true))
        };
        if !ok {
            return Err("A binding names a unit's health or mana, a player's currency, a timer, a stored value or the clock".into());
        }
        Ok(raw.clone())
    }

    /// Zero-based players an audience names: a Player, a Team, a list of players; empty:
    /// everyone.
    fn audience(&self, raw: &Scalar) -> Result<Vec<u8>, String> {
        let one = |raw: &Scalar| -> Result<Vec<u8>, String> {
            match raw {
                Scalar::Handle(Handle {
                    kind: Kind::Team, ..
                }) => {
                    let team = team_number(raw)?;
                    Ok(self
                        .script
                        .teams
                        .owners()
                        .iter()
                        .filter(|o| self.script.teams.team_of(**o) == Some(team.saturating_sub(1)))
                        .filter_map(|o| match o {
                            Owner::Player(p) => Some(*p),
                            Owner::Nobody => None,
                        })
                        .collect())
                }
                raw => match owner_of(raw)? {
                    Owner::Player(p) => Ok(vec![p]),
                    Owner::Nobody => Err("An audience is players, not nobody".into()),
                },
            }
        };
        let mut players = match raw {
            Scalar::Nil => return Ok(Vec::new()),
            Scalar::List(list) => {
                let mut all = Vec::new();
                for p in list {
                    all.extend(one(p)?);
                }
                if all.is_empty() {
                    return Err("An audience names at least one player".into());
                }
                all
            }
            raw => one(raw)?,
        };
        players.sort_unstable();
        players.dedup();
        Ok(players)
    }

    /// A living unit a call names, refused when it is gone.
    fn living(&self, raw: &Scalar) -> Result<&'a crate::entity::Entity, String> {
        let raw = unit(raw)?;
        self.entity(&raw)?
            .filter(|e| alive(e))
            .ok_or_else(|| "The unit is gone".to_string())
    }

    /// An ability content id a call names.
    fn ability_id(&self, raw: &Scalar) -> Result<crate::abilities::AbilityId, String> {
        let id = text(raw, 120)?;
        self.catalog
            .spells
            .find(id)
            .ok_or_else(|| format!("No ability {id}"))
    }

    /// Casts and ranks by binding (`Unit.IssueCast`, `GetAbilityRank`, `SetAbilityRank`).
    fn abilities(&mut self, name: &str, a: &Args) -> Reply {
        let e = self.living(a.get(0))?;
        let binding = text(a.get(1), 64)?;
        let policy = self
            .catalog
            .spells
            .caster(e.definition)
            .ok_or("The unit has no abilities")?;
        let (index, decl) = policy
            .binding(binding)
            .ok_or_else(|| format!("The unit has no ability {binding}"))?;
        match name {
            "Unit.GetAbilityRank" => one(Scalar::Integer(i64::from(
                e.caster
                    .as_ref()
                    .and_then(|c| c.ranks.get(index).copied())
                    .unwrap_or(0),
            ))),
            "Unit.SetAbilityRank" => {
                let ranks = self.catalog.content.abilities.abilities[usize::from(decl.ability.0)]
                    .ranks
                    .len();
                let rank = number(a.get(2), 0.0, ranks as f64)? as u8;
                self.effects.push(crate::mission::MissionEffect::Rank {
                    target: e.id,
                    binding: index,
                    rank,
                });
                none()
            }
            _ => {
                use crate::action::{CastTarget, PlainPoint};
                let aim = match a.get(2) {
                    Scalar::Nil => CastTarget::Unit { entity: e.id.0 },
                    raw @ Scalar::Handle(_) => CastTarget::Unit {
                        entity: self.living(raw)?.id.0,
                    },
                    raw => CastTarget::Point {
                        position: PlainPoint {
                            x: self.coordinate(raw)? as u32,
                            y: self.coordinate(a.get(3))? as u32,
                        },
                    },
                };
                use canopy_content::abilities::Control;
                let control = [Control::Scenario, Control::Ai, Control::Player]
                    .into_iter()
                    .find(|c| decl.allows(*c))
                    .ok_or("The ability cannot be ordered")?;
                self.effects.push(crate::mission::MissionEffect::Cast {
                    target: e.id,
                    binding: binding.to_string(),
                    aim,
                    control,
                });
                none()
            }
        }
    }

    /// Cooldowns and statuses (`Unit.GetCooldown`, `ResetCooldown`, `AddStatus`,
    /// `RemoveStatus`, `HasStatus`).
    fn statuses(&mut self, name: &str, a: &Args) -> Reply {
        let e = self.living(a.get(0))?;
        let ability = match (name, a.get(1)) {
            ("Unit.ResetCooldown", Scalar::Nil) => None,
            (_, raw) => Some(self.ability_id(raw)?),
        };
        let tick = self.state.tick;
        match name {
            "Unit.GetCooldown" => {
                let ready = e
                    .caster
                    .as_ref()
                    .and_then(|c| c.cooldowns.get(&ability.expect("an ability")).copied())
                    .unwrap_or(0);
                one(Scalar::number(
                    f64::from(ready.saturating_sub(tick)) / f64::from(TICKS_PER_SECOND),
                ))
            }
            "Unit.ResetCooldown" => {
                self.effects.push(crate::mission::MissionEffect::Cooldown {
                    target: e.id,
                    ability,
                });
                none()
            }
            "Unit.HasStatus" | "Unit.RemoveStatus" => {
                let ability = ability.expect("an ability");
                let status = match a.get(2) {
                    Scalar::Nil => None,
                    raw => Some(text(raw, 64)?.to_string()),
                };
                let key = match &status {
                    Some(s) => Some(
                        self.catalog
                            .spells
                            .status_named(ability, s)
                            .ok_or_else(|| format!("The ability has no status {s}"))?,
                    ),
                    None => None,
                };
                if name == "Unit.HasStatus" {
                    return one(Scalar::Boolean(e.statuses.iter().any(|s| {
                        s.key.ability == ability && key.is_none_or(|k| s.key == k)
                    })));
                }
                self.effects.push(crate::mission::MissionEffect::Unstatus {
                    target: e.id,
                    ability,
                    status,
                });
                none()
            }
            _ => {
                let ability = ability.expect("an ability");
                let status = text(a.get(2), 64)?.to_string();
                if self.catalog.spells.status_named(ability, &status).is_none() {
                    return Err(format!("The ability has no status {status}"));
                }
                let known = ["seconds", "rank", "source"];
                let ticks = match option(a.get(3), "seconds", &known)? {
                    Scalar::Nil => None,
                    raw => Some(seconds_to_ticks(raw)?),
                };
                let rank = match option(a.get(3), "rank", &known)? {
                    Scalar::Nil => 1,
                    raw => number(raw, 1.0, 20.0)? as u8,
                };
                let source = match option(a.get(3), "source", &known)? {
                    Scalar::Nil => None,
                    raw => Some(self.living(raw)?.id),
                };
                self.effects.push(crate::mission::MissionEffect::Status {
                    target: e.id,
                    source,
                    ability,
                    status,
                    rank,
                    ticks,
                });
                none()
            }
        }
    }

    /// The zero-based player whose persistent store a call names.
    fn store_player(&self, raw: &Scalar) -> Result<u8, String> {
        match owner_of(raw)? {
            Owner::Player(p) => Ok(p),
            _ => Err("Needs a player of the match".into()),
        }
    }

    fn timer(&self, raw: &Scalar) -> Result<String, String> {
        match raw {
            Scalar::Handle(Handle {
                kind: Kind::Timer,
                key,
            }) => Ok(key.clone()),
            _ => Err("Expected a Timer".into()),
        }
    }

    /// The match's seeded randomness, drawn deterministically per run and call.
    fn random(&mut self) -> u64 {
        self.draws += 1;
        let mut x = u64::from(self.state.random)
            ^ (u64::from(self.state.tick) << 20)
            ^ (u64::from(self.draws) << 44)
            ^ 0x9E37_79B9_7F4A_7C15;
        x ^= x >> 33;
        x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
        x ^= x >> 33;
        x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        x ^ (x >> 33)
    }

    /// `Unit.Find` and its kin: living units and buildings matching a filter.
    fn find(&self, filter: &Scalar, owner: Option<Owner>, region_id: Option<String>) -> Reply {
        let known = [
            "owners",
            "definitions",
            "region",
            "near",
            "heroes",
            "kinds",
            "limit",
        ];
        let owners: Option<Vec<Owner>> = match option(filter, "owners", &known)? {
            Scalar::Nil => owner.map(|o| vec![o]),
            Scalar::List(list) => Some(list.iter().map(owner_of).collect::<Result<_, _>>()?),
            _ => return Err("owners is a list of players".into()),
        };
        let definitions: Option<Vec<crate::catalog::Def>> =
            match option(filter, "definitions", &known)? {
                Scalar::Nil => None,
                Scalar::List(list) => Some(
                    list.iter()
                        .map(|d| {
                            let id = text(d, 120)?;
                            self.catalog
                                .find(id)
                                .ok_or_else(|| format!("Unknown definition: {id}"))
                        })
                        .collect::<Result<_, String>>()?,
                ),
                _ => return Err("definitions is a list of ids".into()),
            };
        let region_id = match option(filter, "region", &known)? {
            Scalar::Nil => region_id,
            raw => Some(region(raw)?),
        };
        let circle = match &region_id {
            Some(id) => {
                let r = self
                    .script
                    .region(id)
                    .ok_or_else(|| format!("Unknown region: {id}"))?;
                Some((f64::from(r.x), f64::from(r.y), r.radius))
            }
            None => None,
        };
        let near = match option(filter, "near", &known)? {
            Scalar::Nil => None,
            raw => Some((
                number(raw.field("x"), -1e6, 1e6)?,
                number(raw.field("y"), -1e6, 1e6)?,
                number(raw.field("radius"), 0.0, 1e6)?,
            )),
        };
        let heroes = match option(filter, "heroes", &known)? {
            Scalar::Nil => None,
            Scalar::Boolean(b) => Some(*b),
            _ => return Err("heroes is true or false".into()),
        };
        let kinds: Vec<DefKind> = match option(filter, "kinds", &known)? {
            Scalar::Nil => vec![DefKind::Unit, DefKind::Building],
            Scalar::List(list) => list
                .iter()
                .map(|k| match k {
                    Scalar::String(s) if s == "unit" => Ok(DefKind::Unit),
                    Scalar::String(s) if s == "building" => Ok(DefKind::Building),
                    Scalar::String(s) if s == "item" => Ok(DefKind::Item),
                    _ => Err("kinds lists unit, building or item".to_string()),
                })
                .collect::<Result<_, _>>()?,
            _ => return Err("kinds is a list".into()),
        };
        let limit = match option(filter, "limit", &known)? {
            Scalar::Nil => MOST_FOUND,
            raw => (number(raw, 1.0, MOST_FOUND as f64)? as usize).min(MOST_FOUND),
        };
        let within = |e: &crate::entity::Entity, c: Option<(f64, f64, f64)>| {
            c.is_none_or(|(cx, cy, r)| {
                let (x, y) = cell(e);
                (x - cx).powi(2) + (y - cy).powi(2) <= r * r
            })
        };
        one(Scalar::List(
            self.state
                .entities
                .iter()
                .filter(|e| {
                    alive(e)
                        && e.ready_tick <= self.state.tick
                        && kinds.contains(&self.catalog.kind(e.definition))
                        && owners.as_ref().is_none_or(|o| o.contains(&e.owner))
                        && definitions
                            .as_ref()
                            .is_none_or(|d| d.contains(&e.definition))
                        && heroes.is_none_or(|h| {
                            (self.catalog.get(e.definition).is_hero()
                                && crate::abilities::actor::illusion(e).is_none())
                                == h
                        })
                        && within(e, circle)
                        && within(e, near)
                })
                .take(limit)
                .map(|e| unit_handle(crate::mission::script_name(e)))
                .collect(),
        ))
    }
}

impl crate::mission::sandbox::Host for Api<'_> {
    fn call(&mut self, name: &'static str, args: Vec<Scalar>) -> Reply {
        self.call_v1(name, args).map_err(|reason| {
            if reason == crate::mission::sandbox::SUSPEND {
                reason
            } else {
                format!("{name}: {reason}")
            }
        })
    }

    fn query(&self, name: &str) -> bool {
        spec::function(name).is_some_and(|f| f.query)
    }

    fn listening(&mut self, handlers: &[(String, Scalar)]) {
        if !self.due {
            return;
        }
        let mut events: Vec<String> = handlers.iter().map(|(e, _)| e.clone()).collect();
        events.sort();
        events.dedup();
        self.draft.listening = events;
        // Regions a handler watches by name; the rest are forgotten.
        let mut watched: Vec<String> = handlers
            .iter()
            .filter(|(e, _)| e == "UnitEnteredRegion" || e == "UnitLeftRegion")
            .flat_map(|(_, filter)| match filter.field("region") {
                Scalar::Handle(h) if h.kind == Kind::Region => vec![h.key.clone()],
                _ => Vec::new(),
            })
            .chain(handlers.iter().flat_map(|(e, filter)| {
                if e != "UnitEnteredRegion" && e != "UnitLeftRegion" {
                    return Vec::new();
                }
                match filter.field("regions") {
                    Scalar::List(list) => list
                        .iter()
                        .filter_map(|r| match r {
                            Scalar::Handle(h) if h.kind == Kind::Region => Some(h.key.clone()),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                }
            }))
            .collect();
        watched.sort();
        watched.dedup();
        self.watched = watched;
    }

    fn events(&mut self) -> Vec<(String, Scalar)> {
        let mut out = Vec::new();
        if !self.due {
            return out;
        }
        let tick = self.state.tick;
        if !self.draft.started {
            out.push(("MatchStart".to_string(), Scalar::Table(Vec::new())));
        }
        for event in std::mem::take(&mut self.draft.events) {
            out.push(self.payload(event));
        }
        // Timers due, in the order they fall due (then were made).
        let mut due: Vec<usize> = (0..self.draft.timers.len())
            .filter(|&i| self.draft.timers[i].due <= tick)
            .collect();
        due.sort_by_key(|&i| (self.draft.timers[i].due, self.draft.timers[i].made));
        for &i in &due {
            let t = &self.draft.timers[i];
            out.push((
                "Timer".into(),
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
            "Tick".into(),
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

    fn scene(&mut self) -> Option<String> {
        self.scene_due()
    }
}

impl Api<'_> {
    /// A call of `Namespace.Function`: an operation (a statement inside a scene unless it
    /// only reads), or answered here.
    fn call_v1(&mut self, name: &'static str, args: Vec<Scalar>) -> Reply {
        let query = spec::function(name).is_some_and(|f| f.query);
        // `{}` is as much an empty list as an empty table: lists are where it is asked.
        let args = args
            .into_iter()
            .map(|a| match a {
                Scalar::Table(t) if t.is_empty() => Scalar::List(Vec::new()),
                other => other,
            })
            .collect();
        let a = Args(args);
        match self.translate(name, &a)? {
            Op::Internal(op, args, ret) => {
                let reply = if query || self.cursor.is_none() {
                    self.dispatch(op, args)
                } else {
                    self.statement(op, args)
                }
                .map_err(|e| {
                    e.replace(&format!("mission.{op} "), "")
                        .replace(&format!("mission.{op}"), name)
                })?;
                Ok(self.answer(ret, reply))
            }
            Op::Native if query || self.cursor.is_none() => self.counted(name, &a),
            Op::Native => self.step(|api, _| api.counted(name, &a)),
        }
    }

    /// A native function, counted against the run's call budget.
    fn counted(&mut self, name: &str, a: &Args) -> Reply {
        self.calls += 1;
        if self.calls > super::CALL_LIMIT {
            return Err("Mission API call budget exceeded".into());
        }
        self.native(name, a)
    }

    /// An event as the script hears it: its name and payload table.
    fn payload(&self, event: MapEvent) -> (String, Scalar) {
        let t = |entries: Vec<(&str, Scalar)>| {
            Scalar::table(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
            )
        };
        match event {
            MapEvent::Death {
                unit,
                owner,
                definition,
                killer,
                killer_unit,
                x,
                y,
            } => {
                let hero = self
                    .catalog
                    .find(definition.as_str())
                    .is_some_and(|d| self.catalog.get(d).is_hero());
                (
                    "UnitDied".into(),
                    t(vec![
                        ("unit", unit_handle(unit)),
                        ("definition", Scalar::String(definition.to_string())),
                        ("owner", player_handle(owner)),
                        ("hero", Scalar::Boolean(hero)),
                        ("killer", killer.map_or(Scalar::Nil, player_handle)),
                        ("killerUnit", killer_unit.map_or(Scalar::Nil, unit_handle)),
                        ("x", Scalar::Number(x)),
                        ("y", Scalar::Number(y)),
                    ]),
                )
            }
            MapEvent::Sold {
                ware,
                buyer,
                shop,
                player,
            } => (
                "ItemSold".into(),
                t(vec![
                    ("ware", Scalar::String(ware)),
                    ("buyer", unit_handle(buyer)),
                    ("shop", unit_handle(shop)),
                    ("player", player_handle(player)),
                ]),
            ),
            MapEvent::Created {
                unit,
                owner,
                definition,
            } => (
                "UnitCreated".into(),
                t(vec![
                    ("unit", unit_handle(unit)),
                    ("definition", Scalar::String(definition.to_string())),
                    ("owner", player_handle(owner)),
                ]),
            ),
            MapEvent::Objective { id, state } => (
                "ObjectiveChanged".into(),
                t(vec![
                    ("id", Scalar::String(id)),
                    (
                        "state",
                        Scalar::String(
                            match state {
                                ObjectiveState::Active => "Active",
                                ObjectiveState::Completed => "Completed",
                                ObjectiveState::Failed => "Failed",
                            }
                            .into(),
                        ),
                    ),
                ]),
            ),
            MapEvent::Leveled { unit, owner, level } => (
                "HeroLeveled".into(),
                t(vec![
                    ("unit", unit_handle(unit)),
                    ("owner", player_handle(owner)),
                    ("level", Scalar::Integer(i64::from(level))),
                ]),
            ),
            MapEvent::PickedUp { unit, owner, item } => (
                "ItemPickedUp".into(),
                t(vec![
                    ("unit", unit_handle(unit)),
                    ("owner", player_handle(owner)),
                    ("item", Scalar::String(item.to_string())),
                ]),
            ),
            MapEvent::Defeated { player } => (
                "PlayerDefeated".into(),
                t(vec![("player", player_handle(player))]),
            ),
            MapEvent::Interface {
                player,
                node,
                action,
                index,
            } => (
                "UIAction".into(),
                t(vec![
                    ("player", player_handle(player)),
                    ("node", Scalar::String(node)),
                    ("action", Scalar::String(action)),
                    (
                        "index",
                        index.map_or(Scalar::Nil, |i| Scalar::Integer(i64::from(i) + 1)),
                    ),
                ]),
            ),
            MapEvent::Damaged {
                unit,
                owner,
                definition,
                amount,
                source,
                source_owner,
                attack,
            } => (
                "UnitDamaged".into(),
                t(vec![
                    ("unit", unit_handle(unit)),
                    ("owner", player_handle(owner)),
                    ("definition", Scalar::String(definition.to_string())),
                    ("amount", Scalar::Integer(i64::from(amount))),
                    ("source", source.map_or(Scalar::Nil, unit_handle)),
                    (
                        "sourceOwner",
                        source_owner.map_or(Scalar::Nil, player_handle),
                    ),
                    ("attack", Scalar::Boolean(attack)),
                ]),
            ),
            MapEvent::Cast {
                unit,
                owner,
                ability,
                target,
                x,
                y,
                item,
            } => (
                "AbilityCast".into(),
                t(vec![
                    ("unit", unit_handle(unit)),
                    ("owner", player_handle(owner)),
                    ("ability", Scalar::String(ability.to_string())),
                    ("target", target.map_or(Scalar::Nil, unit_handle)),
                    ("x", Scalar::number(x)),
                    ("y", Scalar::number(y)),
                    (
                        "item",
                        item.map_or(Scalar::Nil, |i| Scalar::String(i.to_string())),
                    ),
                ]),
            ),
            MapEvent::Researched {
                player,
                research,
                building,
            } => (
                "ResearchCompleted".into(),
                t(vec![
                    ("player", player_handle(player)),
                    ("research", Scalar::String(research.to_string())),
                    ("building", unit_handle(building)),
                ]),
            ),
            MapEvent::Trained {
                unit,
                owner,
                definition,
                building,
            } => (
                "UnitTrained".into(),
                t(vec![
                    ("unit", unit_handle(unit)),
                    ("owner", player_handle(owner)),
                    ("definition", Scalar::String(definition.to_string())),
                    ("building", unit_handle(building)),
                ]),
            ),
            MapEvent::Constructed {
                unit,
                owner,
                definition,
            } => (
                "ConstructionFinished".into(),
                t(vec![
                    ("unit", unit_handle(unit)),
                    ("owner", player_handle(owner)),
                    ("definition", Scalar::String(definition.to_string())),
                ]),
            ),
            MapEvent::Said { player, text } => (
                "ChatMessage".into(),
                t(vec![
                    ("player", player_handle(player)),
                    ("text", Scalar::String(text)),
                ]),
            ),
            MapEvent::Ended { winners } => (
                "MatchEnded".into(),
                t(vec![(
                    "winners",
                    Scalar::List(winners.into_iter().map(player_handle).collect()),
                )]),
            ),
            MapEvent::Raised { name, data } => (
                "Custom".into(),
                t(vec![("name", Scalar::String(name)), ("data", data)]),
            ),
        }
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
                    (x - cx).powi(2) + (y - cy).powi(2) <= radius * radius
                })
                .map(|e| (crate::mission::script_name(e), e.owner))
                .collect();
            let names: Vec<String> = now.iter().map(|(n, _)| n.clone()).collect();
            let Some(before) = self.draft.inside.insert(id.clone(), names.clone()) else {
                continue;
            };
            let region = Scalar::Handle(Handle::new(Kind::Region, id));
            for (name, owner) in &now {
                if !before.contains(name) {
                    out.push((
                        "UnitEnteredRegion".into(),
                        Scalar::table(vec![
                            ("unit".into(), unit_handle(name.clone())),
                            ("region".into(), region.clone()),
                            ("owner".into(), player_handle(*owner)),
                        ]),
                    ));
                }
            }
            for name in before.iter().filter(|n| !names.contains(n)) {
                let owner =
                    entity_by_placement(self.state, name).map_or(Owner::Nobody, |e| e.owner);
                out.push((
                    "UnitLeftRegion".into(),
                    Scalar::table(vec![
                        ("unit".into(), unit_handle(name.clone())),
                        ("region".into(), region.clone()),
                        ("owner".into(), player_handle(owner)),
                    ]),
                ));
            }
        }
        self.watched = watched;
    }
}
