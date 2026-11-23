//! Defend (OpenHyperAI's `aba_defend`). For each lane, its furthest allied structure under
//! threat (enemy heroes seen near it lately, or enemy creeps in its reach), the more urgent
//! the further in (a first tower less than a second, the base most) and the more hurt.
//! Who goes depends on the threat, by position: one enemy calls mid or the support, two
//! the offlaner too and the carry from near, three or more everyone; and someone of mid
//! and offlane always answers. Cores leave a creep-only push to the support; one enemy hero
//! is left to an ally already there. Its desire falls with the hero's health, with its
//! distance, when hit lately; it is nothing for a first or second tower about to fall,
//! little beside an enemy hero (fights are the attack mode's), little while the team pushes
//! together elsewhere.
//!
//! Its think fights the enemy heroes at the structure, then its attackers (the strongest
//! creep first), else stands by it.

use super::{
    Bot, Ctx, Mode, Want, far, near, permille, picture::Picture, push::tier, remap, roles, ticks,
};
use crate::ai::{
    Beat,
    frame::{Frame, Known},
    geography::dist,
};

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    let here = bot.k.p;
    if bot.level < 3 {
        return None;
    }
    let close = p.foes_near(here, near(900.0)).count();
    if close > 0 && p.allies_near(here, near(900.0)).count() >= close {
        return Some(Want::new(Mode::Defend, 300));
    }
    // The team pushing together elsewhere: don't split.
    let pushing = p.allies.iter().any(|a| {
        a.k.id != bot.k.id
            && p.allies_near(a.k.p, near(1600.0)).count() >= p.group()
            && p.foe_structures
                .iter()
                .any(|s| dist(s.p, a.k.p) <= near(1600.0))
    });
    if pushing {
        return Some(Want::new(Mode::Defend, 100));
    }
    let recently_hit = bot.hit_by_hero(tick, 5) || bot.hit_by_tower(tick, 5);
    if p.foes_near(here, near(1600.0)).count() > 0 {
        return Some(Want::new(Mode::Defend, 100));
    }
    let mut best: Option<Want> = None;
    for lane in 0..3u8 {
        let Some((bld, tier_of, urgent)) = furthest(f, p, lane) else {
            continue;
        };
        let level_floor = match bot.pos {
            1 | 2 => 6,
            3 => 5,
            _ => 4,
        };
        let d_lane = dist(here, bld.p);
        if lane != bot.lane && d_lane > far(p, 3000.0) && bot.level < level_floor {
            continue;
        }
        let threat = threat(c, bld);
        let heroes = recent_foes(c, bld, near(1600.0));
        let should = should_defend(c, bot, bld, heroes + (threat.1 * 0.2).floor() as usize);
        let quiet = recent_foes(c, bld, near(1200.0)) == 0;
        if !should
            && (d_lane > far(p, 4000.0) && quiet
                || quiet && p.allies_near(bld.p, near(1600.0)).count() >= 1)
        {
            consider(&mut best, Want::new(Mode::Defend, 100).on(bld.id).at(bld.p));
            continue;
        }
        // The lane's need: enemy heroes near, creeps in its reach.
        let need = remap(threat.0 as f64 + threat.1 * 0.25, 0.0, 3.0, 0.0, 1.0);
        if need <= 0.0 {
            continue;
        }
        let enemies = recent_foes(c, bld, near(2500.0));
        let allies = p.allies_near(bld.p, near(2500.0)).count();
        let core = !bot.support;
        let ally_there = p
            .allies
            .iter()
            .any(|a| a.k.id != bot.k.id && dist(a.k.p, bld.p) <= near(1600.0));
        if enemies == 0 && (ally_there || core) {
            consider(&mut best, Want::new(Mode::Defend, 100).on(bld.id).at(bld.p));
            continue;
        }
        if enemies == 1 && (allies > 1 || ally_there && super::push::level_lead(c) >= 0.0) {
            consider(&mut best, Want::new(Mode::Defend, 100).on(bld.id).at(bld.p));
            continue;
        }
        let max = ((if tier_of >= 3 && allies >= enemies {
            1.0f64
        } else {
            0.98
        }) + if should { 0.1 } else { 0.0 })
        .min(1.0);
        let floor = if should { 0.25 } else { 0.1 };
        let mut d = remap(
            bot.hp,
            0.75,
            0.2,
            remap(need * urgent, 0.0, 1.0, floor, max),
            0.25,
        );
        if let Some(e) = p.foes.iter().find(|e| e.k.id == bot.plan.target)
            && e.hp < 0.6
            && bot.hp > e.hp
            && dist(e.k.p, here) < near(1500.0)
        {
            d *= 0.4;
        }
        if d_lane > far(p, 4000.0) {
            if quiet || bot.hit_by_hero(tick, 2) {
                d *= 0.5;
            }
            d = remap(d_lane / far(p, 4000.0), 0.0, 2.0, d, 0.1);
        }
        let hp = super::picture::share(f, bld);
        if tier_of == 1 && hp <= 0.15 || tier_of == 2 && hp <= 0.10 {
            continue;
        }
        // Lost: about to fall with more attackers than defenders can match; the next
        // structure is defended instead.
        let defenders = p
            .allies_near(bld.p, near(1600.0))
            .filter(|a| a.k.id != bot.k.id)
            .count()
            + 1;
        if tier_of < 4 && hp < 0.25 && recent_foes(c, bld, near(1600.0)) > defenders {
            continue;
        }
        if recently_hit {
            d *= 0.4;
        }
        consider(
            &mut best,
            Want::new(Mode::Defend, permille(d)).on(bld.id).at(bld.p),
        );
    }
    best
}

fn consider(best: &mut Option<Want>, w: Want) {
    if best.is_none_or(|b| w.desire > b.desire) {
        *best = Some(w);
    }
}

/// OpenHyperAI's `GetFurthestBuildingOnLane`: the lane's outermost allied structure, its
/// tier, and how urgent its fall is.
fn furthest<'f, 'a>(f: &Frame, p: &Picture<'f, 'a>, lane: u8) -> Option<(&'f Known<'a>, u8, f64)> {
    let ancient = p.ancient(f, true);
    let bld = p
        .ally_structures
        .iter()
        .copied()
        .filter(|k| super::picture::bearing(p.home, p.enemy, k.p) == lane)
        .filter(|k| ancient.is_none_or(|a| a.id != k.id))
        .max_by(|a, b| {
            (dist(a.p, p.home) - dist(a.p, p.enemy))
                .total_cmp(&(dist(b.p, p.home) - dist(b.p, p.enemy)))
                .then(b.id.cmp(&a.id))
        })
        .or(ancient)?;
    let t = tier(f, p, bld, true);
    let hp = super::picture::share(f, bld);
    let urgent = match t {
        1 => remap(hp, 0.25, 1.0, 0.5, 1.0),
        2 => remap(hp, 0.25, 1.0, 1.0, 2.0),
        3 => remap(hp, 0.25, 1.0, 1.5, 2.0),
        _ => 3.0,
    };
    Some((bld, t, urgent))
}

/// Enemy heroes seen near `bld` lately, and the weight of enemy creeps at it (a fifth each
/// in OpenHyperAI's count, kept whole here).
fn threat(c: &Ctx, bld: &Known) -> (usize, f64) {
    let p = c.p;
    let heroes = recent_foes(c, bld, near(1800.0));
    let creeps = p
        .foe_creeps
        .iter()
        .filter(|x| dist(x.k.p, bld.p) <= near(1600.0))
        .count() as f64;
    (heroes, creeps)
}

/// Enemy heroes seen within `r` of `bld` in the last five seconds.
fn recent_foes(c: &Ctx, bld: &Known, r: f64) -> usize {
    let tick = c.f.tick;
    c.s.watch
        .iter()
        .filter(|w| w.hostile && w.died <= w.seen && w.seen + ticks(5) >= tick)
        .filter(|w| dist(crate::ai::geography::Pt::new(w.x, w.y), bld.p) <= r)
        .count()
}

/// OpenHyperAI's `ShouldDefend`: by the threat and the hero's position.
fn should_defend(c: &Ctx, bot: &Bot, bld: &Known, threat: usize) -> bool {
    let p = c.p;
    let near_bld = dist(bot.k.p, bld.p) <= far(p, 3200.0);
    let yes = match threat {
        0 => false,
        1 => bot.pos == 2 || bot.support && nearest_support(c, bot, bld),
        2 => {
            bot.pos == 2 || bot.pos == 3 || bot.support && nearest_support(c, bot, bld) || near_bld
        }
        _ => true,
    };
    // One of mid and offlane always answers: the nearer.
    let nearest_flex = p
        .allies
        .iter()
        .filter(|a| matches!(roles::of(c.f, a.k.owner).pos, 2 | 3))
        .min_by(|a, b| {
            dist(a.k.p, bld.p)
                .total_cmp(&dist(b.k.p, bld.p))
                .then(a.k.id.cmp(&b.k.id))
        })
        .is_some_and(|a| a.k.id == bot.k.id);
    let yes = yes || nearest_flex && threat > 0;
    if yes && bot.hit_by_hero(c.f.tick, 5) {
        return nearest_flex;
    }
    yes
}

/// Whether `bot` is the support nearest `bld` (OpenHyperAI's closest of positions 4 and 5).
fn nearest_support(c: &Ctx, bot: &Bot, bld: &Known) -> bool {
    c.p.allies
        .iter()
        .filter(|a| roles::of(c.f, a.k.owner).support)
        .min_by(|a, b| {
            dist(a.k.p, bld.p)
                .total_cmp(&dist(b.k.p, bld.p))
                .then(a.k.id.cmp(&b.k.id))
        })
        .is_some_and(|a| a.k.id == bot.k.id)
}

pub fn think(b: &mut Beat, c: &Ctx, bot: &Bot, want: Want) {
    let (f, p) = (c.f, c.p);
    let here = bot.k.p;
    let Some(bld) = f.get(want.target) else {
        super::laning::lane_play(b, c, bot, bot.lane);
        return;
    };
    let search = bot.reach.max(near(900.0));
    if let Some(e) = p
        .foes_near(bld.p, near(1600.0))
        .filter(|e| dist(e.k.p, here) <= search)
        .min_by(|a, b| a.k.hp.cmp(&b.k.hp).then(a.k.id.cmp(&b.k.id)))
    {
        super::attack(b, bot.k, e.k.id, false, "Defend against the enemy hero");
        return;
    }
    if p.foes_near(bld.p, near(1600.0)).count() == 0
        && let Some(x) = p
            .foe_creeps
            .iter()
            .filter(|x| dist(x.k.p, here) <= near(900.0) + bot.reach)
            .max_by(|a, b| {
                super::dps_of(f, a.k, bld)
                    .total_cmp(&super::dps_of(f, b.k, bld))
                    .then(b.k.id.cmp(&a.k.id))
            })
    {
        super::attack(b, bot.k, x.k.id, false, "Clear the creeps at the structure");
        return;
    }
    let at = super::offset(bld.p, p.enemy, 3.0);
    super::go(b, bot.k, at, true, "Defend the structure under attack");
}
