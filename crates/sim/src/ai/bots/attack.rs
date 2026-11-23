//! Attack (OpenHyperAI's attack mode, `override_generic/mode_attack_generic`): for each
//! enemy hero within six seconds' walk, what its allies there deal it in three seconds
//! against its health, what the enemies near deal this hero (towers too) against its own.
//! It is wanted (900) when its side is stronger and deals a fifth of the target's health,
//! or holds the numbers there and deals three tenths, either way surviving the enemy's
//! three seconds with room to spare; most (1000) when a team fight is on within ten
//! seconds. In the laning phase it harasses an enemy hero within reach while nothing hits
//! it and its side holds the numbers, and stops when creeps would take a quarter of its
//! health. An ally's fight within reach (a support's, or anyone's after the laning phase)
//! calls it too. Its think steps out of a tower's fire and picks the target worth most:
//! within reach, hurt, hit by allies, with the numbers on its side.

use super::{
    Bot, Ctx, Mode, Want, edge, far, laning_phase, near, permille, picture::Hero, remap, toward,
};
use crate::ai::{
    Beat,
    geography::{Pt, dist},
};

/// Seconds a fighter walks to a fight.
const REACH_SECS: f64 = 6.0;

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    let here = bot.k.p;
    let laning = laning_phase(tick, bot.worth);
    if laning {
        let creeps: f64 = p
            .foe_creeps
            .iter()
            .filter(|x| x.target == Some(bot.k.id) && dist(x.k.p, here) <= near(600.0))
            .map(|x| super::dps_of(f, x.k, bot.k) * 5.0)
            .sum::<f64>()
            - bot.regen * 5.0;
        if creeps >= 0.25 * bot.health {
            return Some(Want::new(Mode::Attack, 0));
        }
    }
    let fight = p.fight_location();
    let travel = |h: &Hero, to: &crate::ai::frame::Known| {
        (edge(f, h.k, to) - h.reach).max(0.0) / speed_of(f, h.k).max(0.5)
    };
    let mut best: Option<(i32, f64, u32)> = None;
    for e in &p.foes {
        let d = dist(here, e.k.p);
        let t_me = travel(&bot.me, e.k);
        let reachable = if laning {
            d <= near(1600.0)
        } else {
            t_me <= REACH_SECS
        };
        if !reachable {
            continue;
        }
        let e_health = f64::from(e.k.hp.unwrap_or(0));
        // Never after a hero under its tower that no creeps tank, unless the kill is
        // certain or three push together late (OpenHyperAI leaves this to its retreat's
        // tower rules, which come too late in a three-a-side lane).
        let certain = e_health <= bot.blow(f, e.k) * 2.0 && edge(f, bot.k, e.k) <= bot.reach + 1.0;
        let guarded = p.foe_towers_at(e.k.p).any(|t| p.tanks(t) < 2);
        let group = super::late(tick) && p.allies_near(here, near(1600.0)).count() >= p.group();
        if guarded && !certain && !group {
            continue;
        }
        let e_regen = f.stats(e.k).map_or(0.0, |s| s.health_regen);
        let mut ours: f64 = p
            .allies
            .iter()
            .filter(|a| travel(a, e.k) <= REACH_SECS)
            .filter(|a| {
                a.k.id == bot.k.id
                    || a.target == Some(e.k.id)
                    || edge(f, a.k, e.k) <= a.reach + near(200.0)
            })
            .map(|a| three_seconds(f, a, e.k))
            .sum::<f64>()
            - e_regen * 3.0;
        ours += p
            .ally_towers
            .iter()
            .filter(|t| dist(t.k.p, e.k.p) <= t.reach)
            .map(|t| t.dps * 3.0)
            .sum::<f64>();
        let numbers =
            p.allies_near(e.k.p, near(1200.0)).count() >= p.foes_near(e.k.p, near(1200.0)).count();
        if laning
            && !bot.hit_by_hero(tick, 3)
            && !bot.hit_by_creep(tick, 2)
            && numbers
            && !bot.retreating()
            && edge(f, bot.k, e.k) <= bot.reach
            && super::laning::safe(c, e.k.p)
        {
            consider(&mut best, 900, score(c, bot, e), e.k.id);
            continue;
        }
        let theirs: f64 = p
            .foes
            .iter()
            .filter(|x| x.hp >= 0.25 && travel(x, bot.k) <= REACH_SECS)
            .map(|x| three_seconds(f, x, bot.k))
            .sum::<f64>()
            + p.foe_towers
                .iter()
                .filter(|t| !t.k.remembered && dist(t.k.p, here) <= near(1200.0) + t.reach - 10.0)
                .filter(|t| t.target == Some(bot.k.id) || p.tanks(t) < 2)
                .map(|t| t.dps * 3.0)
                .sum::<f64>();
        let lives = bot.health > 1.15 * theirs;
        // And it kills clearly faster than it dies (three a side trade evenly otherwise;
        // OpenHyperAI's thresholds alone take every even fight).
        let faster = e_health * theirs * 1.3 < bot.health * ours.max(1.0);
        let b1 = p.stronger(here, near(1600.0)) && ours >= 0.2 * e_health && lives && faster;
        let b2 = numbers && ours >= 0.3 * e_health && lives && faster;
        // A team fight calls it while it would live through it or the numbers hold there.
        let b3 = (lives || numbers)
            && fight.is_some_and(|at| {
                (dist(at, here) - bot.reach).max(0.0) / bot.speed.max(0.5) <= 10.0
            });
        if !(b1 || b2 || b3) {
            continue;
        }
        let desire = if d <= near(2000.0) || t_me <= 10.0 {
            let towered = p.foe_towers.iter().any(|t| t.target == Some(bot.k.id));
            if laning && bot.plan.mode == Mode::Attack && (bot.hit_by_tower(tick, 2) || towered) {
                100
            } else if b3 {
                1000
            } else {
                900
            }
        } else {
            500
        };
        consider(&mut best, desire, score(c, bot, e), e.k.id);
    }
    if let Some((d, _, id)) = best {
        return Some(Want::new(Mode::Attack, d).on(id));
    }
    // An ally's fight: an ally within reach engages an enemy hero near it.
    if bot.support || !laning {
        for a in p.allies.iter().filter(|a| a.k.id != bot.k.id) {
            if dist(a.k.p, here) > far(p, 4000.0) {
                continue;
            }
            let Some(e) = a
                .target
                .and_then(|t| p.foes.iter().find(|e| e.k.id == t))
                .filter(|e| dist(e.k.p, a.k.p) <= near(1600.0))
            else {
                continue;
            };
            // Half the side at most comes (never fewer than two): the nearest.
            let mine = dist(here, a.k.p);
            let nearer = p
                .allies
                .iter()
                .filter(|x| x.k.id != bot.k.id && x.k.id != a.k.id)
                .filter(|x| dist(x.k.p, a.k.p) < mine)
                .count();
            if nearer >= (p.team / 2).max(2) {
                continue;
            }
            let even = p.allies_near(e.k.p, near(1600.0)).count()
                >= p.foes_near(e.k.p, near(1600.0)).count();
            if even || p.stronger(a.k.p, near(1200.0)) {
                return Some(Want::new(Mode::Attack, permille(0.9)).on(e.k.id).at(a.k.p));
            }
        }
    }
    None
}

fn consider(best: &mut Option<(i32, f64, u32)>, desire: i32, score: f64, id: u32) {
    let better = match *best {
        None => true,
        Some((d, s, i)) => desire > d || desire == d && (score > s || score == s && id < i),
    };
    if better {
        *best = Some((desire, score, id));
    }
}

/// A hero's cells per second.
fn speed_of(f: &crate::ai::frame::Frame, k: &crate::ai::frame::Known) -> f64 {
    let base = f
        .def(k)
        .behaviors
        .movement
        .as_ref()
        .map_or(5.0, |m| m.speed);
    f.stats(k).map_or(base, |s| {
        base * f64::from(s.move_speed_permille.max(1)) / 1000.0
    })
}

/// What `h` deals `target` in three seconds: its weapon, with its ready spells counted as
/// in its strength.
fn three_seconds(f: &crate::ai::frame::Frame, h: &Hero, target: &crate::ai::frame::Known) -> f64 {
    let base = f.power(h.k).max(1e-6);
    let spells = (h.power / base).max(1.0);
    super::dps_of(f, h.k, target) * 3.0 * spells
}

/// OpenHyperAI's target score: within reach, hurt, hit by allies attacking it, the numbers
/// near; half near an enemy tower before the late game.
fn score(c: &Ctx, bot: &Bot, e: &Hero) -> f64 {
    let (f, p) = (c.f, c.p);
    let d = dist(bot.k.p, e.k.p).max(0.5);
    let allied: f64 = p
        .allies
        .iter()
        .filter(|a| a.k.id == bot.k.id || a.target == Some(e.k.id))
        .filter(|a| dist(a.k.p, e.k.p) <= near(1200.0))
        .map(|a| super::dps_of(f, a.k, e.k) * 5.0)
        .sum();
    let numbers = p.allies_near(bot.k.p, near(900.0)).count() as f64
        - p.foes_near(bot.k.p, near(900.0)).count() as f64;
    let x = remap(numbers, -4.0, 4.0, 0.0, 1.6);
    // e^x - 1, by its series (exact arithmetic only, D4).
    let grow = x + x * x / 2.0 + x * x * x / 6.0 + x * x * x * x / 24.0;
    let tower = if !super::late(f.tick)
        && p.foe_towers
            .iter()
            .any(|t| dist(t.k.p, e.k.p) <= near(800.0) + t.reach - 10.0)
    {
        0.5
    } else {
        1.0
    };
    (bot.reach.max(1.0) / d).min(1.0) * (1.05 - e.hp) * allied * (grow + 0.05) * tower
}

pub fn think(b: &mut Beat, c: &Ctx, bot: &Bot, want: Want) {
    let (f, p) = (c.f, c.p);
    let here = bot.k.p;
    // A tower shooting it outside a team fight: away from it when it hurts.
    if p.fighting(here, near(1600.0)) < 2
        && let Some(t) = p.foe_towers.iter().find(|t| t.target == Some(bot.k.id))
    {
        let incoming: f64 = p
            .foes_on(bot.k.id)
            .map(|e| super::dps_of(f, e.k, bot.k) * 3.0)
            .sum::<f64>()
            + p.foe_creeps
                .iter()
                .filter(|x| x.target == Some(bot.k.id))
                .map(|x| super::dps_of(f, x.k, bot.k) * 3.0)
                .sum::<f64>()
            + t.dps * 3.0;
        if incoming / (bot.health + bot.regen * 3.0) >= 0.2 {
            let (ux, uy) = toward(t.k.p, here);
            let away = Pt::new(
                t.k.p.x + ux * (t.reach + near(800.0) * 0.5),
                t.k.p.y + uy * (t.reach + near(800.0) * 0.5),
            );
            super::go(b, bot.k, away, false, "Get out of the tower's fire");
            return;
        }
    }
    // The best target near; else the wanted one (an ally's fight: walk there first).
    let target = p
        .foes_near(here, near(1200.0))
        .map(|e| (score(c, bot, e), e))
        .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.k.id.cmp(&a.1.k.id)))
        .map(|(_, e)| e.k.id)
        .unwrap_or(want.target);
    if let Some(at) = want.at
        && target == want.target
        && p.foes
            .iter()
            .find(|e| e.k.id == target)
            .is_none_or(|e| dist(e.k.p, here) > near(1600.0))
    {
        super::go(b, bot.k, at, true, "Join the ally's fight");
        return;
    }
    if target != 0 {
        super::attack(b, bot.k, target, false, "Fight the enemy hero");
    }
}
