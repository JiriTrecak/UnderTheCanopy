//! Roam: OpenHyperAI's lane gank (`mode_roam_generic`, `ActualGankDesire` and
//! `CheckLaneToGank`), which it ships switched off; here it is on, with its slips mended
//! (the level it reads, mid barred from the roam it allows). In the laning phase the mid
//! hero (from level 6) and the offlaner (from 4), healthy and with mana, look at the other
//! lanes: one where enemy heroes stand, its wave pressed back to its first allied tower, an
//! ally there to fight with. The nearer, the more wanted; more when the enemy there is not
//! more numerous. It commits for 30 seconds, gives up 15 seconds after arriving or when
//! the lane empties, and rests three minutes before the next. Once there, the fight itself
//! is the attack mode's.

use super::{Bot, Ctx, Mode, Want, far, laning_phase, near, offset, remap, ticks};
use crate::ai::{Beat, geography::dist};

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    let here = bot.k.p;
    if !laning_phase(tick, bot.worth) || bot.hit_by_hero(tick, 2) {
        return None;
    }
    if bot.plan.gank_lane != 0 {
        let lane = bot.plan.gank_lane - 1;
        let at = front(c, lane)?;
        let there = p.foes_near(at, near(1600.0)).count();
        let tired = bot.plan.gank_arrived > 0 && tick > bot.plan.gank_arrived + ticks(15);
        if there == 0 || tired || tick > bot.plan.gank_since + ticks(30) {
            return None;
        }
        return Some(Want::new(Mode::Roam, 900).on(u32::from(lane)).at(at));
    }
    // OpenHyperAI's roamers: mid from level 6, a support from 4 (healthy, with mana).
    let able = if bot.pos == 2 {
        bot.level >= 6 && bot.hp > 0.7 && bot.mp > 0.5
    } else {
        bot.support && bot.level >= 4 && bot.hp > 0.6 && bot.mp > 0.5
    };
    if !able || tick < bot.plan.gank_after || p.foes_near(here, near(800.0)).count() > 0 {
        return None;
    }
    let mut best: Option<(f64, u8)> = None;
    for lane in 0..3u8 {
        if lane == bot.lane {
            continue;
        }
        let Some(at) = front(c, lane) else {
            continue;
        };
        let Some(tower) = p.outer_tower(lane) else {
            continue;
        };
        let foes = p.foes_near(at, near(1600.0)).count();
        let d = dist(here, at);
        if foes == 0 || d > far(p, 4000.0) {
            continue;
        }
        let allies = p
            .allies_near(at, near(1200.0))
            .filter(|a| a.k.id != bot.k.id)
            .count();
        // An ally to fight beside, and not already more allies there than enemies.
        if dist(at, tower.k.p) > near(2500.0) || allies == 0 || allies > foes {
            continue;
        }
        let mut desire = remap(d, far(p, 4000.0), near(600.0), 0.5, 0.75);
        if foes <= allies {
            desire += 0.1;
        }
        if best.is_none_or(|b| desire > b.0) {
            best = Some((desire.min(0.9), lane));
        }
    }
    let (d, lane) = best?;
    let at = front(c, lane)?;
    Some(
        Want::new(Mode::Roam, super::permille(d))
            .on(u32::from(lane))
            .at(at),
    )
}

/// Where the waves meet on `lane`.
fn front(c: &Ctx, lane: u8) -> Option<crate::ai::geography::Pt> {
    let l = &c.p.lanes[usize::from(lane)];
    l.front().map(|s| l.at(s))
}

pub fn think(b: &mut Beat, c: &Ctx, bot: &Bot, want: Want) {
    let tick = b.f.tick;
    let lane = want.target as u8;
    let Some(at) = want.at else {
        return;
    };
    let arrived = dist(bot.k.p, at) <= near(600.0);
    super::update_plan(b, bot.k.id, |x| {
        if x.gank_lane != lane + 1 {
            x.gank_lane = lane + 1;
            x.gank_since = tick;
            x.gank_arrived = 0;
        }
        if arrived && x.gank_arrived == 0 {
            x.gank_arrived = tick;
        }
    });
    let to = offset(at, c.p.home, near(300.0));
    super::go(b, bot.k, to, true, "Rotate to gank another lane");
}
