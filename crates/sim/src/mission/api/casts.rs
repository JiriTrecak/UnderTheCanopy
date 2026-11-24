//! What a computer-controlled caster would do now, for a script that plays its own
//! computer seats: the next ability to learn and the cast to make, both by the one caster
//! decision the engine's computers share ([`crate::abilities::decide`]).

use super::{Api, Args, Reply, one, unit_handle};
use crate::{
    abilities::{
        Ctx, cast,
        decide::{self, Choice, HeroPlay, Seat},
    },
    entity::{Entity, Milli},
    mission::{sandbox::Scalar, script_name, systems::sees},
    state::State,
    vision::VISIBLE,
};

/// The cast a computer would make with `unit` now: `{binding, target?, x?, y?}`.
pub fn find_cast(api: &mut Api, a: &Args) -> Reply {
    let e = api.living(a.get(0).unit()?)?;
    let options = a.get(1);
    let flag = |name: &str| -> Result<bool, String> {
        Ok(options
            .field(name)
            .opt()
            .map(|f| f.flag())
            .transpose()?
            .unwrap_or(false))
    };
    let hero_play = flag("heroPlay")?.then_some(HeroPlay {
        retreating: flag("retreating")?,
    });
    let Some(choice) = api.systems.cast(api.state, e, hero_play) else {
        return one(Scalar::Nil);
    };
    let mut fields = vec![("binding".into(), Scalar::String(choice.binding))];
    match choice.aim {
        cast::Aim::Unit(id) => {
            if let Some(t) = api.state.entities.get(id) {
                fields.push(("target".into(), unit_handle(script_name(t))));
            }
        }
        cast::Aim::Point(p) => {
            fields.push(("x".into(), Scalar::number(f64::from(p.x) / 1000.0)));
            fields.push(("y".into(), Scalar::number(f64::from(p.y) / 1000.0)));
        }
    }
    one(Scalar::table(fields))
}

/// The ability binding a computer would learn next with the hero; nil without a point to
/// spend or anything to learn.
pub fn get_next_learn(api: &mut Api, a: &Args) -> Reply {
    let e = api.living(a.get(0).unit()?)?;
    let level =
        crate::stats::Stats::of(api.catalog, e, crate::stats::research(api.state, e.owner)).level;
    one(decide::next_to_learn(api.catalog, e, level)
        .map_or(Scalar::Nil, |d| Scalar::String(d.id.clone())))
}

/// The cast `caster` makes now as its owner sees the field: its own units and the hostiles
/// in sight (a hostile's mana counts as full).
pub fn of(
    ctx: &Ctx,
    state: &State,
    caster: &Entity,
    hero_play: Option<HeroPlay>,
) -> Option<Choice> {
    let me = caster.owner;
    let systems = crate::mission::systems::Live {
        catalog: ctx.catalog(),
        spells: Some(ctx),
    };
    let hostile = |e: &Entity| {
        e.owner != me
            && ctx.senses.opponents(
                me,
                None,
                e.owner,
                e.unit
                    .as_ref()
                    .and_then(|u| u.camp.as_ref())
                    .map(|c| c.id.as_str()),
            )
    };
    let mut observed = Vec::new();
    let mut hostiles = Vec::new();
    for e in state.entities.iter() {
        if e.hp.is_none_or(|hp| hp == 0) || e.ready_tick > state.tick || !e.present() {
            continue;
        }
        let foe = hostile(e);
        if e.owner != me && !(foe && sees(&systems, state, me, e)) {
            continue;
        }
        let mut actor = crate::abilities::actor::of(&ctx.senses, state, e);
        if foe {
            actor.mana = actor.max_mana;
            hostiles.push(e.id);
        }
        observed.push(actor);
    }
    let me_actor = observed.iter().find(|a| a.id == caster.id)?.clone();
    let terrain = ctx.senses.terrain;
    let cells = ctx.senses.sight(state).cells(me);
    let open = |x: i32, y: i32| {
        terrain
            .cell(i64::from(x), i64::from(y))
            .is_some_and(|c| terrain.walkable(c))
    };
    let aimable = |p: Milli, visible: bool| {
        let cell = terrain.cell(i64::from(p.x / 1000), i64::from(p.y / 1000));
        cell.is_some()
            && (!visible
                || cell
                    .zip(cells)
                    .is_some_and(|(c, f)| f.get(c as u32) == VISIBLE))
    };
    let seat = Seat {
        observed: &observed,
        hostile: &|t| hostiles.contains(&t.id),
        open: &open,
        aimable: &aimable,
        due: &|_| true,
        hero_play,
    };
    decide::choose(ctx, state, caster, &me_actor, &seat, &mut |_| true)
}
