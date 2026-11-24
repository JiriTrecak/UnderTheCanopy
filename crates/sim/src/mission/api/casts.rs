//! `Unit.FindCasts`: the casts a unit could make now, each ability and item use at the aim
//! its declared AI scores best among what its owner sees (D27's scorer, which autocast,
//! camp casters and the skirmish AI share). Which of them to make is the script's choice.

use super::{Api, Args, Reply, one, unit_handle};
use crate::{
    abilities::{
        self, Ctx,
        actor::{self, Actor, Side},
        cast, library, program,
    },
    entity::{Entity, Milli},
    mission::{
        sandbox::Scalar,
        script_name,
        systems::{Cast, sees},
    },
    state::State,
};
use canopy_content::abilities::{AiIntent, AiPreference, Control, TargetingKind};

/// Hero weight a cast is scored with when the call gives none.
const HEROES: f64 = 1.0;

pub fn find_casts(api: &mut Api, a: &Args) -> Reply {
    let e = api.living(a.get(0).unit()?)?;
    let heroes = a
        .get(1)
        .field("heroWeight")
        .opt()
        .map(|w| w.number())
        .transpose()?
        .unwrap_or(HEROES);
    let casts = api.systems.casts(api.state, e, heroes);
    let row = |c: Cast| {
        let mut fields = vec![
            ("binding".into(), Scalar::String(c.binding)),
            ("ability".into(), Scalar::String(c.ability.to_string())),
            ("unlock".into(), Scalar::Integer(i64::from(c.unlock))),
            ("cost".into(), Scalar::Integer(i64::from(c.cost))),
            ("cooldown".into(), Scalar::number(c.cooldown)),
            ("ready".into(), Scalar::Boolean(c.ready)),
            ("preference".into(), Scalar::String(c.preference.into())),
            ("raised".into(), Scalar::Boolean(c.raised)),
            ("score".into(), Scalar::number(c.score)),
            ("heroScore".into(), Scalar::number(c.hero_score)),
        ];
        if let Some(item) = c.item {
            fields.push(("item".into(), Scalar::String(item.to_string())));
        }
        if let Some(intent) = c.intent {
            fields.push(("intent".into(), Scalar::String(intent.into())));
        }
        if let Some(t) = c.target.and_then(|t| api.state.entities.get(t)) {
            fields.push(("target".into(), unit_handle(script_name(t))));
        }
        if let Some((x, y)) = c.at {
            fields.push(("x".into(), Scalar::number(x)));
            fields.push(("y".into(), Scalar::number(y)));
        }
        Scalar::table(fields)
    };
    one(Scalar::List(casts.into_iter().map(row).collect()))
}

/// The casts `caster` could make now: every learned ability and item use whose declared AI
/// the computer may follow, at its best aim with `heroes` weighing what happens to heroes.
pub fn of(ctx: &Ctx, state: &State, caster: &Entity, heroes: f64) -> Vec<Cast> {
    let catalog = ctx.catalog();
    let Some(caster_state) = caster.caster.as_deref() else {
        return Vec::new();
    };
    let tick = state.tick;
    let me = caster.owner;
    let hostile = |e: &Entity| e.owner != me && ctx.senses.opponents(me, None, e.owner, camp(e));
    // What the owner observes: its own living units and the hostiles in sight; a hostile's
    // mana is private, so it counts as full.
    let mut observed: Vec<Actor> = Vec::new();
    let mut enemy = Vec::new();
    let systems = crate::mission::systems::Live {
        catalog,
        spells: Some(ctx),
    };
    for e in state.entities.iter() {
        if e.hp.is_none_or(|hp| hp == 0) || e.ready_tick > tick || !crate::spatial::present(e) {
            continue;
        }
        let foe = hostile(e);
        if e.owner != me && !(foe && sees(&systems, state, me, e)) {
            continue;
        }
        let mut a = actor::of(&ctx.senses, state, e);
        if e.owner != me {
            a.mana = a.max_mana;
        }
        observed.push(a);
        enemy.push(foe);
    }
    let Some(at) = observed.iter().position(|a| a.id == caster.id) else {
        return Vec::new();
    };
    let me_actor = observed[at].clone();
    let side = |i: usize| if enemy[i] { Side::Enemy } else { Side::Ally };
    let corpses = abilities::corpses::visible(ctx, state, &me_actor);
    let terrain = ctx.senses.terrain;
    let mut out = Vec::new();
    for bound in abilities::bound::all(catalog, caster) {
        let decl = bound.decl;
        let Some(ai) = decl.ai.as_ref().filter(|_| decl.allows(Control::Ai)) else {
            continue;
        };
        let spell = ctx.ability(decl.ability);
        if bound.rank == 0 || library::passive(spell) || spell.autocast.is_some() {
            continue;
        }
        let rank = bound.rank;
        let binding = bound.slot.map_or_else(
            || decl.id.clone(),
            |slot| abilities::bound::item_binding(usize::from(slot)),
        );
        let item = bound.slot.and_then(|slot| {
            let def = caster
                .equipment
                .as_ref()?
                .slots
                .get(usize::from(slot))
                .copied()??;
            Some(catalog.id(def).clone())
        });
        let item_ready = bound.slot.map_or(0, |slot| {
            caster
                .equipment
                .as_ref()
                .and_then(|q| q.runtime.get(usize::from(slot)).cloned().flatten())
                .map_or(0, |r| r.ready_tick)
        });
        let cost = library::value(spell, rank, &spell.cast.cost.amount).max(0) as u32;
        let cooled = caster_state
            .cooldowns
            .get(&decl.ability)
            .copied()
            .unwrap_or(0)
            .max(item_ready);
        let ready = cooled <= tick && caster_state.mana >= cost;
        let raised = spell.persistent.as_ref().is_some_and(|p| p.toggle)
            && state
                .abilities
                .instances
                .iter()
                .any(|i| i.source == caster.id && i.ability == decl.ability);
        let mut cast = Cast {
            binding,
            ability: catalog.content.abilities.abilities[usize::from(decl.ability.0)]
                .id
                .clone(),
            item,
            unlock: decl
                .learning
                .as_ref()
                .and_then(|l| l.first().copied())
                .unwrap_or(0),
            cost,
            cooldown: f64::from(cooled.saturating_sub(tick))
                / f64::from(crate::mission::TICKS_PER_SECOND),
            ready,
            preference: match ai.preference {
                AiPreference::Enemy => "Enemy",
                AiPreference::WoundedAlly => "WoundedAlly",
            },
            intent: ai.intent.map(|i| match i {
                AiIntent::Utility => "Utility",
                AiIntent::Escape => "Escape",
                AiIntent::Reinforce => "Reinforce",
                AiIntent::Scout => "Scout",
            }),
            raised,
            target: None,
            at: None,
            score: 0.0,
            hero_score: 0.0,
        };
        if !ready {
            out.push(cast);
            continue;
        }
        // A raised stance with a declared threat radius is worth lowering with no enemy
        // near (casting it again lowers it).
        if raised {
            if let Some(radius) = ai.threat_radius {
                let reach = i64::from(radius + radius / 2) * 1000;
                let near = observed.iter().enumerate().any(|(i, t)| {
                    t.unit && enemy[i] && actor::within(t.position, me_actor.position, reach)
                });
                if !near {
                    cast.target = Some(caster.id);
                    cast.score = 1.0;
                }
            }
            out.push(cast);
            continue;
        }
        if let Some(intent) = ai.intent.filter(|&i| i != AiIntent::Utility) {
            // An escape lands on open ground.
            let usable = |x: i32, y: i32| {
                intent != AiIntent::Escape
                    || terrain
                        .cell(i64::from(x), i64::from(y))
                        .is_some_and(|c| terrain.walkable(c))
            };
            let aims = abilities::ai::player_strategic(
                ctx,
                state,
                intent,
                decl.ability,
                rank,
                &me_actor,
                &observed,
                &usable,
            );
            if let Some(&aim) = aims.first() {
                aim_at(&mut cast, aim);
                cast.score = 1.0;
            }
            out.push(cast);
            continue;
        }
        let score = |aim: &program::Aim, focus: abilities::ai::Focus| {
            abilities::ai::player_score(
                ctx,
                state,
                &me_actor,
                decl.ability,
                rank,
                aim,
                &observed,
                ai.preference,
                &corpses,
                ai.threat_radius,
                focus,
            )
        };
        let weighed = abilities::ai::Focus {
            heroes,
            heroes_only: false,
        };
        let t = &spell.targeting;
        let range = library::value(spell, rank, &t.range) as f64 * 1000.0;
        let pool: Vec<usize> = if t.kind == TargetingKind::Caster {
            vec![at]
        } else {
            (0..observed.len()).collect()
        };
        let mut best: Option<(f64, u32, cast::Aim, program::Aim)> = None;
        let mut consider = |value: f64, key: u32, aim: cast::Aim, program: program::Aim| {
            if value > 0.0
                && best
                    .as_ref()
                    .is_none_or(|b| value > b.0 || value == b.0 && key < b.1)
            {
                best = Some((value, key, aim, program));
            }
        };
        for i in pool {
            let e = &observed[i];
            let s = side(i);
            let fits = (t.kind == TargetingKind::Point
                || (cast::matches_target(spell, e, &me_actor, s) && cast::accepts(spell, e, s)))
                && (e.unit || t.include_buildings == Some(true))
                && (e.id != me_actor.id || t.allow_self || t.kind == TargetingKind::Caster)
                && actor::within(e.position, me_actor.position, range as i64)
                && (t.kind == TargetingKind::Caster || s.is(&t.relations));
            if !fits {
                continue;
            }
            let (aim, program) = match t.kind {
                TargetingKind::Point => {
                    let p = cell_of(e.position);
                    (cast::Aim::Point(p), program::Aim::Point(p))
                }
                _ => (
                    cast::Aim::Unit(e.id),
                    program::Aim::Unit(Box::new(e.clone())),
                ),
            };
            let value = score(&program, weighed);
            consider(value, e.id.0, aim, program);
        }
        if t.kind == TargetingKind::Point && !t.visible {
            for (id, point) in abilities::ai::corpse_points(spell, &corpses) {
                if !actor::within(point, me_actor.position, range as i64) {
                    continue;
                }
                let program = program::Aim::Point(point);
                let value = score(&program, weighed);
                consider(value, id.0, cast::Aim::Point(point), program);
            }
        }
        if let Some((value, _, aim, program)) = best {
            aim_at(&mut cast, aim);
            cast.score = value;
            cast.hero_score = score(
                &program,
                abilities::ai::Focus {
                    heroes: 1.0,
                    heroes_only: true,
                },
            );
        }
        out.push(cast);
    }
    out
}

/// The camp a neutral unit belongs to.
fn camp(e: &Entity) -> Option<&str> {
    e.unit.as_ref()?.camp.as_ref().map(|c| c.id.as_str())
}

/// A position rounded to its cell's corner, as a point aim takes it.
fn cell_of(p: Milli) -> Milli {
    let round = |v: i32| crate::math::round_half_up(f64::from(v) / 1000.0) as i32 * 1000;
    Milli {
        x: round(p.x),
        y: round(p.y),
    }
}

fn aim_at(cast: &mut Cast, aim: cast::Aim) {
    match aim {
        cast::Aim::Unit(id) => cast.target = Some(id),
        cast::Aim::Point(p) => {
            cast.at = Some((f64::from(p.x) / 1000.0, f64::from(p.y) / 1000.0));
        }
    }
}
