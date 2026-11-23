//! Farm (OpenHyperAI's `mode_farm_generic` with `aba_site`): after the laning phase, while
//! the hero is poor for its level ("time to farm") and the game not late. Never with an
//! enemy hero at the base, near it when the enemy is stronger or engaging it, beside an
//! ally's fight it could join, with the whole team together (it groups instead), or with a
//! last enemy hero alive. Its desire rises with health, capped from 0.3 at ten minutes to
//! 0.6 at twenty:
//!
//! - An enemy wave within reach: farm it (a creep one blow kills, else the one it was
//!   hitting, else the weakest: OpenHyperAI's `GetAttackableWeakestUnit`), out of tower
//!   fire.
//! - No wave near: the nearest lane front with no enemy hero by it (OpenHyperAI sets this
//!   place and never walks there; here it walks).
//! - A camp: the nearest it can beat (camps on the enemy's side count half again as far),
//!   that no ally is nearer or at; found empty, it is left until the next minute (camps
//!   come back each minute, as Dota's).

use super::{
    Bot, Cleared, Ctx, Mode, Want, far, laning_phase, late, near, permille, remap, seconds, ticks,
};
use crate::ai::{
    Beat,
    geography::{Pt, dist},
};

/// What farm goes for: a wave (`target` 0), a lane front (1), a camp (2 plus its index).
const WAVE: u32 = 0;
const FRONT: u32 = 1;
const CAMP: u32 = 2;

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    let t = seconds(tick);
    let here = bot.k.p;
    if laning_phase(tick, bot.worth) || t < 50.0 {
        return None;
    }
    if p.foes_alive() <= 1 && p.foes_known >= 2 && p.allies.len() >= 2 {
        return None;
    }
    // A push window, or a lead late: the side pushes instead.
    let pr = super::push::pressure(c);
    if pr.window || pr.lead >= 2.0 && late(tick) {
        return None;
    }
    let ancient = p.ancient(f, true).map_or(p.home, |k| k.p);
    if p.foes_near(ancient, far(p, 3000.0)).count() > 0 {
        return None;
    }
    if p.foes_near(here, near(1600.0)).count() > 0
        && (!p.stronger(here, near(1600.0)) || p.foes_on(bot.k.id).count() > 0)
    {
        return None;
    }
    // An ally's fight near: join it rather than farm.
    for a in p
        .allies_near(here, near(1600.0))
        .filter(|a| a.k.id != bot.k.id)
    {
        if a.target.is_some_and(|t| p.foes.iter().any(|e| e.k.id == t)) {
            let fighters = p
                .allies_near(a.k.p, near(1200.0))
                .filter(|x| x.target.is_some_and(|t| p.foes.iter().any(|e| e.k.id == t)))
                .count();
            if fighters + 1 >= p.foes_near(a.k.p, near(1200.0)).count() {
                return None;
            }
        }
    }
    if p.fight_location()
        .is_some_and(|at| dist(at, here) <= near(2500.0))
        && bot.level >= 18
    {
        return None;
    }
    // The team together (a group: three-fifths of the side) late, or mid's: no farming.
    let together = p
        .allies
        .iter()
        .any(|a| p.allies_near(a.k.p, near(1600.0)).count() >= p.group());
    if together && (late(tick) || bot.pos == 2 || bot.worth >= 15000) {
        return None;
    }
    let cap = remap(t, 600.0, 1200.0, 0.3, 0.6);
    let time = bot.core()
        && time_to_farm(bot)
        && bot.plan.mode != Mode::Defend
        && !late(tick)
        && (t > 480.0 || bot.level >= 8);
    if time {
        if dist(here, p.enemy) > far(p, 4000.0) {
            let wave: Vec<_> = p
                .foe_creeps
                .iter()
                .filter(|x| x.lane.is_some() && dist(x.k.p, here) <= near(1600.0))
                .collect();
            if !wave.is_empty() {
                let n = wave.len() as f64;
                let at = Pt::new(
                    wave.iter().map(|x| x.k.p.x).sum::<f64>() / n,
                    wave.iter().map(|x| x.k.p.y).sum::<f64>() / n,
                );
                let d = remap(bot.hp, 0.2, 0.4, 0.7, 0.75).min(cap);
                return Some(Want::new(Mode::Farm, permille(d)).on(WAVE).at(at));
            }
        }
        // OpenHyperAI walks to a free lane front until 25 minutes (17 at our length).
        if tick < ticks(17 * 60) {
            let front = (0..3)
                .filter_map(|l| {
                    let lane = &p.lanes[l];
                    lane.front().map(|s| lane.at(s))
                })
                .filter(|&at| p.foes_near(at, near(1400.0)).count() == 0)
                .min_by(|a, b| dist(*a, here).total_cmp(&dist(*b, here)));
            if let Some(at) = front {
                let d = remap(bot.hp, 0.2, 0.35, 0.7, 0.75).min(cap);
                return Some(Want::new(Mode::Farm, permille(d)).on(FRONT).at(at));
            }
        }
        if let Some(i) = camp(c, bot) {
            if bot.health <= 200.0 {
                return Some(Want::new(Mode::Farm, 100).on(CAMP + i as u32));
            }
            let d = remap(bot.hp, 0.2, 0.4, 0.7, 0.9).min(cap);
            return Some(Want::new(Mode::Farm, permille(d)).on(CAMP + i as u32));
        }
    }
    if late(tick) || bot.level >= 18 {
        let i = camp(c, bot)?;
        return Some(Want::new(Mode::Farm, permille(0.25f64.min(cap))).on(CAMP + i as u32));
    }
    None
}

/// OpenHyperAI's `IsTimeToFarm` for a core: poor for its level.
fn time_to_farm(bot: &Bot) -> bool {
    let (lv, nw) = (bot.level, bot.worth);
    lv < 10 && nw < 5000 || lv < 15 && nw < 10000 || lv < 20 && nw < 16000 || lv < 25 && nw < 21000
}

/// The camp it would farm: the nearest (the enemy's side half again as far) it can beat,
/// with no ally nearer it or at it, not found empty this minute.
fn camp(c: &Ctx, bot: &Bot) -> Option<usize> {
    let (f, p) = (c.f, c.p);
    let here = bot.k.p;
    let mine = f.power(bot.k);
    f.geo
        .camps
        .iter()
        .enumerate()
        .filter(|(_, site)| !c.s.cleared.iter().any(|x| x.camp == site.id))
        .filter(|(_, site)| {
            let strength: f64 = site
                .composition
                .iter()
                .map(|&d| f.nominal_power(f.definition(d), None, None, None, None))
                .sum();
            mine >= strength * 1.3 && bot.hp > 0.6
        })
        .filter(|(_, site)| {
            let d = dist(here, site.point);
            !p.allies.iter().any(|a| {
                a.k.id != bot.k.id
                    && (dist(a.k.p, site.point) <= near(800.0)
                        || dist(a.k.p, site.point) + 4.0 < d
                            && dist(a.k.p, site.point) <= far(p, 2000.0))
            })
        })
        .map(|(i, site)| {
            let d = dist(here, site.point);
            let theirs = dist(site.point, p.home) > dist(site.point, p.enemy);
            (i, if theirs { d * 1.5 } else { d })
        })
        .filter(|&(_, d)| d <= far(p, 15000.0))
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(i, _)| i)
}

pub fn think(b: &mut Beat, c: &Ctx, bot: &Bot, want: Want) {
    let (f, p) = (c.f, c.p);
    let here = bot.k.p;
    let tick = f.tick;
    // A tower hitting it: well away from it.
    if let Some(t) = p
        .foe_towers
        .iter()
        .filter(|t| !t.k.remembered && dist(t.k.p, here) <= near(1600.0))
        .find(|t| {
            t.target == Some(bot.k.id)
                || bot.hit_by_tower(tick, 5) && dist(t.k.p, here) <= t.reach + 2.0
        })
    {
        let away = super::offset(t.k.p, p.home, t.reach + 4.0);
        super::go(b, bot.k, away, false, "Get out of the tower's fire");
        return;
    }
    match want.target {
        WAVE | FRONT => {
            let wave: Vec<_> = p
                .foe_creeps
                .iter()
                .filter(|x| x.lane.is_some() && dist(x.k.p, here) <= near(900.0) + bot.reach)
                .filter(|x| super::laning::safe(c, x.k.p))
                .collect();
            let target = super::weakest(c, bot, &wave);
            if let Some(x) = target {
                super::attack(b, bot.k, x.id, false, "Farm the enemy wave");
                return;
            }
            if let Some(at) = want.at {
                let at = if super::laning::safe(c, at) {
                    at
                } else {
                    super::laning::out_of_reach(c, at)
                };
                super::go(b, bot.k, at, false, "Walk to farm a lane");
            }
        }
        n => {
            let i = (n - CAMP) as usize;
            let Some(site) = f.geo.camps.get(i) else {
                return;
            };
            let creatures: Vec<_> = p
                .neutrals
                .iter()
                .filter(|x| dist(x.k.p, site.point) <= site.radius + 8.0)
                .collect();
            if let Some(x) = creatures
                .iter()
                .min_by(|a, b| a.k.hp.cmp(&b.k.hp).then(a.k.id.cmp(&b.k.id)))
            {
                super::attack(b, bot.k, x.k.id, false, "Farm a jungle camp");
                return;
            }
            if dist(here, site.point) <= 4.0
                || f.visible(site.point) && dist(here, site.point) <= near(600.0)
            {
                // Empty: until the next minute.
                let minute = ticks(60);
                let until = (tick / minute + 1) * minute;
                b.s.heroes.cleared.push(Cleared {
                    camp: site.id.clone(),
                    until,
                });
                return;
            }
            super::go(b, bot.k, site.point, false, "Walk to a jungle camp");
        }
    }
}
