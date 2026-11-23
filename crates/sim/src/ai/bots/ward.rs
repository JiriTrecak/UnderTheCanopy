//! Wards (OpenHyperAI's `mode_ward_generic` with `aba_ward_utility`): the team's warder
//! (the position with a support's duties) carrying a ward (an item whose use places sight
//! on the ground) plants it when nothing keeps it busy (not retreating, fighting, defending
//! or just hit by a hero, not while the team pushes deep or the base is attacked). The
//! spots: ahead of each lane's outermost allied tower, where the lane's fights come, and
//! the power-up spots; never one an own ward still sees (two ward radii, as Dota's 3200
//! units for 1600 of sight) or one an enemy hero is nearer. Wanted at 0.9 for its health
//! squared, as OpenHyperAI weighs it.

use super::{Bot, Ctx, Mode, Planted, Want, far, near, permille};
use crate::{
    abilities,
    action::{Action, CastTarget, PlainPoint},
    ai::{
        Beat,
        frame::Frame,
        geography::{Pt, dist},
    },
};
use canopy_content::abilities::{Effect, Operation};

/// A ward the hero carries: its slot, its use's range and how long its sight lasts.
pub struct Ward {
    pub slot: usize,
    pub range: f64,
    pub ticks: u32,
    pub radius: f64,
}

/// The ward the hero carries, if any.
pub fn carried(f: &Frame, hero: &crate::ai::frame::Known) -> Option<Ward> {
    let e = f.own_entity(hero)?;
    let spells = f.input.spells;
    for x in abilities::bound::all(f.catalog(), e) {
        let Some(slot) = x.slot else {
            continue;
        };
        let spell = spells.ability(x.decl.ability);
        let vision = spell
            .on_release
            .iter()
            .flat_map(Operation::effects)
            .find_map(|effect| match effect {
                Effect::Vision(v) => Some(v),
                _ => None,
            });
        if let Some(v) = vision
            && spell.targeting.kind == canopy_content::abilities::TargetingKind::Point
        {
            let rank = x.rank.max(1);
            return Some(Ward {
                slot: usize::from(slot),
                range: abilities::library::value(spell, rank, &spell.targeting.range) as f64,
                ticks: abilities::library::value(spell, rank, &v.amount).max(0) as u32,
                radius: abilities::library::value(spell, rank, &v.radius).max(1) as f64,
            });
        }
    }
    None
}

/// The ward spots: ahead of each lane's outermost allied tower, and the power-up spots.
fn spots(c: &Ctx) -> Vec<Pt> {
    let p = c.p;
    let mut out = Vec::new();
    for lane in 0..3u8 {
        let l = &p.lanes[usize::from(lane)];
        if let Some(t) = p.outer_tower(lane) {
            let s = l.project(t.k.p).0;
            out.push(l.at(s + near(1600.0)));
        }
    }
    out.extend(c.s.spots.iter().map(|s| Pt::new(s.x, s.y)));
    out
}

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    if !bot.support {
        return None;
    }
    let ward = carried(f, bot.k)?;
    let busy = bot.retreating() && bot.plan.desire > 750
        || bot.plan.mode == Mode::Rune
        || bot.plan.mode == Mode::Defend
        || bot.going_on_someone()
        || p.foes_on(bot.k.id).count() > 0
        || bot.hit_by_hero(tick, 5);
    let ancient = p.ancient(f, true).map_or(p.home, |k| k.p);
    if busy || super::push::team_deep(c) || p.foes_near(ancient, far(p, 3200.0)).count() > 0 {
        return None;
    }
    let here = bot.k.p;
    let seen = 2.0 * ward.radius;
    let spot = spots(c)
        .into_iter()
        .filter(|&s| !c.s.wards.iter().any(|w| dist(Pt::new(w.x, w.y), s) <= seen))
        .filter(|&s| f.geo.inside(s) && dist(here, s) <= far(p, 3200.0))
        .filter(|&s| {
            let closer = p.foes.iter().any(|e| dist(e.k.p, s) < dist(here, s));
            !(closer
                && p.foes_near(s, near(1200.0)).count() > p.allies_near(s, near(1200.0)).count())
        })
        .min_by(|a, b| dist(*a, here).total_cmp(&dist(*b, here)))?;
    let res = 0.9;
    Some(Want::new(Mode::Ward, permille(bot.hp * res * res)).at(spot))
}

pub fn think(b: &mut Beat, _c: &Ctx, bot: &Bot, want: Want) {
    let f = b.f;
    let (Some(at), Some(ward)) = (want.at, carried(f, bot.k)) else {
        return;
    };
    if dist(bot.k.p, at) > ward.range - 0.5 {
        super::go(b, bot.k, at, false, "Walk to the ward spot");
        return;
    }
    let point = PlainPoint {
        x: at.x.max(0.0) as u32,
        y: at.y.max(0.0) as u32,
    };
    if b.emit(
        Action::CastAbility {
            actor: bot.k.id,
            binding: abilities::bound::item_binding(ward.slot),
            target: CastTarget::Point { position: point },
        },
        "Plant a ward",
    ) {
        let until = f.tick + ward.ticks;
        b.s.heroes.wards.push(Planted {
            x: at.x,
            y: at.y,
            until,
        });
    }
}
