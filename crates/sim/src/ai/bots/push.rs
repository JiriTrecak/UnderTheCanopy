//! Push (OpenHyperAI's `aba_push`). Its desire for a lane, from level 3 with the whole team
//! at 6: none while enemies stand at the base, never alone against every enemy alive, nor
//! two down; capped near the enemy base unless three together, when hurt, beside a fight
//! it holds the numbers in; then half, more for a level lead and for each enemy hero down,
//! times its health, up to 0.82. Late, every hero takes the team's lane: the one whose
//! front the allies stand nearest, fewer enemy heroes by it, the furthest pushed halved,
//! allies already there counted; before that each core pushes the lane nearest it. Near
//! the enemy ancient with it open, it hits the ancient.
//!
//! Its think stands at the allied front (ahead for a healthy melee, behind for range, back
//! when outnumbered), backs off when a tower shoots it, clears the enemy creeps first (not
//! those under or past a tower), then hits the structure that scores best (barracks first,
//! then towers, the ancient last; near it and near the front; none another tower guards
//! untanked), keeping it a while.

use super::{
    Bot, Ctx, Mode, Want, edge, far, laning_phase, late, near, permille, picture::Picture, remap,
    ticks,
};
use crate::ai::{
    Beat,
    frame::{Frame, Known},
    geography::{Pt, dist},
};

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    let here = bot.k.p;
    if bot.level < 3 {
        return None;
    }
    let pr = pressure(c);
    // OpenHyperAI's ceiling, higher in a window or with a clear lead.
    let mut max = if pr.window {
        0.9f64
    } else if pr.lead >= 2.0 {
        0.88
    } else {
        0.82
    };
    let allies_here = p.allies_near(here, near(1600.0)).count();
    let enemies_here = p.foes_near(here, near(1600.0)).count();
    let alive_allies = p.allies.len();
    let alive_enemies = p.foes_alive();
    let lane = choose(c, bot, &pr);
    let ancient = p.ancient(f, true).map_or(p.home, |k| k.p);
    let want = |d: f64| Some(Want::new(Mode::Push, permille(d)).on(u32::from(lane)));
    if p.foes_near(ancient, far(p, 2200.0)).count() > 0 {
        return want(0.05);
    }
    // Never alone (a third of the side near at most) against most of the enemy team alive
    // (Dota's five have two to a lane; three a side have one): then it pushes only a lane
    // no enemy hero was seen near lately, and from the late game the team gathers.
    if allies_here * 3 <= p.team.max(3) && alive_enemies >= p.most_foes() && !late(tick) && !pr.on()
    {
        let l = &p.lanes[usize::from(lane)];
        let at = l.ours.map(|s| l.at(s))?;
        let watched = c.s.watch.iter().any(|w| {
            w.hostile
                && w.died <= w.seen
                && w.seen + ticks(10) >= tick
                && dist(Pt::new(w.x, w.y), at) <= far(p, 3000.0)
        });
        if watched {
            return None;
        }
    }
    if alive_allies + 2 <= alive_enemies {
        return None;
    }
    let l = &p.lanes[usize::from(lane)];
    let front = l.ours.map(|s| l.at(s));
    // Deep in the enemy base only together: three-fifths of the side (three of Dota's
    // five, two of three).
    // In a push window, or in the last third of a match, two together suffice.
    let endgame = tick >= ticks(24 * 60);
    let together = if pr.window || endgame {
        allies_here >= 2.min(alive_allies)
    } else {
        allies_here * 5 >= p.team.max(3) * 3
    };
    if front.is_some_and(|at| dist(at, p.enemy) < far(p, 5000.0))
        && (!together || alive_allies < alive_enemies)
    {
        max = max.min(0.08);
    }
    if bot.hp < 0.5 {
        max = max.min(0.25);
    }
    let close = p.foes_near(here, near(900.0)).count();
    if close > 0 && allies_here >= close {
        max = max.min(0.3);
    }
    if lane != bot.lane && laning_phase(tick, bot.worth) {
        return want(0.02);
    }
    if p.allies.iter().any(|a| a.level < 6) {
        return None;
    }
    if bot.plan.mode == Mode::Defend && bot.plan.desire >= 800 {
        max = 0.75;
    }
    let mut push = 0.5;
    if p.foes_near(ancient, far(p, 4500.0)).count() > 0
        && p.allies_near(ancient, far(p, 4500.0)).count() == 0
    {
        max = 0.65;
    }
    let lead = level_lead(c);
    let big = lead > 2.0;
    if allies_here < enemies_here && allies_here < alive_enemies && alive_allies < alive_enemies {
        if big && allies_here + 1 >= enemies_here {
            max = max.min(0.6);
        } else {
            return want(0.1);
        }
    }
    // The enemy ancient open and near: hit it.
    if let Some(a) = p.ancient(f, false)
        && !a.remembered
        && edge(f, bot.k, a) < near(1000.0)
        && super::picture::share(f, a) > 0.0
        && bot.hp > 0.5
    {
        return Some(Want::new(Mode::Push, 980).on(u32::from(lane)).at(a.p));
    }
    let numbers = alive_enemies == 0
        || alive_allies >= alive_enemies
        || alive_allies >= alive_enemies + 2
        || lead > 2.0 && alive_allies + 1 >= alive_enemies;
    if numbers {
        if lead > 0.0 {
            push += remap(lead, 0.0, 8.0, 0.0, 0.8);
        }
        if alive_allies > alive_enemies {
            push += remap((alive_allies - alive_enemies) as f64, 1.0, 3.0, 0.1, 0.4);
        }
        // OpenHyperAI's net worth lead grows through a match; the enemy's is unknown here,
        // so the late game itself stands in for it.
        push += remap(super::seconds(tick), 900.0, 1500.0, 0.0, 0.8)
            + remap(super::seconds(tick), 1440.0, 1920.0, 0.0, 0.5);
        // A window (enemy heroes down) or a clear lead: the side commits.
        if pr.window {
            push += 0.4 + 0.2 * p.foes_down as f64;
        }
        if pr.lead >= 2.0 {
            push += 0.3;
        }
        if pr.broken[usize::from(lane)] {
            push += 0.2;
        }
        // Commit or leave: a push under way with the numbers fades slowly (a window ends
        // with the enemy respawn, often before the group arrives); outnumbered, it leaves.
        let d = remap(push * bot.hp, 0.0, 1.0, 0.0, max);
        let held = if bot.plan.mode == Mode::Push
            && allies_here >= enemies_here.max(1)
            && bot.hp >= 0.5
            && bot.plan.desire <= 950
        {
            f64::from(bot.plan.desire - 5) / 1000.0
        } else {
            0.0
        };
        return want(d.max(held));
    }
    want(if lane == 0 { 0.1 } else { 0.02 })
}

/// The lane `bot` pushes: late, in a window or with a clear lead the team's, before that
/// the one whose allied front is nearest it.
fn choose(c: &Ctx, bot: &Bot, pr: &Pressure) -> u8 {
    if late(c.f.tick) || pr.on() {
        return team_lane(c);
    }
    let p = c.p;
    (0..3u8)
        .filter_map(|l| {
            let lane = &p.lanes[usize::from(l)];
            lane.ours.map(|s| (dist(lane.at(s), bot.k.p), l))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map_or(bot.lane, |x| x.1)
}

/// OpenHyperAI's `WhichLaneToPush`, the same for every hero of the team: the allies'
/// summed distance to each lane's front, a twentieth more per enemy hero near it, halved
/// for the lane pushed furthest, divided by the allies already there; the middle on a tie.
pub fn team_lane(c: &Ctx) -> u8 {
    let (f, p) = (c.f, c.p);
    let fronts: Vec<Pt> = (0..3)
        .map(|l| {
            let lane = &p.lanes[l];
            lane.ours
                .map(|s| lane.at(s))
                .or_else(|| p.outer_tower(l as u8).map(|t| t.k.p))
                .unwrap_or(p.home)
        })
        .collect();
    // How far each lane is pushed: its outermost known enemy structure, from their home.
    let depth: Vec<f64> = (0..3u8)
        .map(|l| p.foe_outer(f, l).map_or(0.0, |k| dist(k.p, p.enemy)))
        .collect();
    let deepest = (0..3).find(|&l| (0..3).all(|o| o == l || depth[l] + 4.0 < depth[o]));
    let mut best = (f64::MAX, 0u8);
    for l in [0usize, 1, 2] {
        let at = fronts[l];
        let mut score: f64 = p.allies.iter().map(|a| dist(a.k.p, at)).sum();
        let enemies =
            c.s.watch
                .iter()
                .filter(|w| w.hostile && w.died <= w.seen)
                .filter(|w| dist(Pt::new(w.x, w.y), at) <= near(1600.0))
                .count();
        score *= 1.0 + 0.05 * enemies as f64;
        if deepest == Some(l) {
            score *= 0.5;
        }
        // Its enemy barracks down: OpenHyperAI halves it again.
        if c.s
            .score
            .fallen
            .iter()
            .any(|x| !x.ours && x.barracks && usize::from(x.lane) == l)
        {
            score *= 0.5;
        }
        score /= 1.0 + 0.25 * p.allies_near(at, near(1600.0)).count() as f64;
        if score < best.0 || score == best.0 && l == 0 {
            best = (score, l as u8);
        }
    }
    best.1
}

/// What drives a side to commit (beyond OpenHyperAI, whose bots end Dota games on net
/// worth and Roshan): a window while enemy heroes are down and more of us live, a lead in
/// levels, kills and structures as seen, the lanes whose enemy barracks are down (their
/// waves come stronger).
pub struct Pressure {
    pub window: bool,
    pub lead: f64,
    pub broken: [bool; 3],
}

impl Pressure {
    pub fn on(&self) -> bool {
        self.window || self.lead >= 2.0
    }
}

pub fn pressure(c: &Ctx) -> Pressure {
    let p = c.p;
    let s = &c.s.score;
    let team = p.team.max(1) as f64;
    let lead = level_lead(c)
        + (f64::from(s.kills) - f64::from(s.losses)) / team / 2.0
        + (f64::from(s.taken) - f64::from(s.lost)) * 0.4;
    let mut broken = [false; 3];
    for x in s.fallen.iter().filter(|x| !x.ours && x.barracks) {
        broken[usize::from(x.lane)] = true;
    }
    Pressure {
        window: p.foes_down >= 1 && p.allies.len() > p.foes_alive(),
        lead,
        broken,
    }
}

/// Our average hero level against the enemy's (as last seen).
pub fn level_lead(c: &Ctx) -> f64 {
    let p = c.p;
    let ours =
        p.allies.iter().map(|a| f64::from(a.level)).sum::<f64>() / p.allies.len().max(1) as f64;
    let foes: Vec<f64> =
        c.s.watch
            .iter()
            .filter(|w| w.hostile)
            .map(|w| f64::from(w.level))
            .collect();
    if foes.is_empty() {
        return 0.0;
    }
    ours - foes.iter().sum::<f64>() / foes.len() as f64
}

/// A structure's tier on its lane: 1 for the outermost known, counting inward; the ancient
/// 4.
pub fn tier(f: &Frame, p: &Picture, k: &Known, ours: bool) -> u8 {
    let (home, ancient) = if ours {
        (p.home, p.ancient(f, true))
    } else {
        (p.enemy, p.ancient(f, false))
    };
    if ancient.is_some_and(|a| a.id == k.id) {
        return 4;
    }
    // By the share of the way from its home to the other's: towers past a third are the
    // first tier, past a quarter the second.
    let q = dist(home, k.p) / p.span;
    if q > 0.36 {
        1
    } else if q > 0.25 {
        2
    } else {
        3
    }
}

/// OpenHyperAI's `IsTeamPushingSecondTierOrHighGround`: an ally with two others near
/// stands by an enemy tower past the first tier or the enemy ancient.
pub fn team_deep(c: &Ctx) -> bool {
    let (f, p) = (c.f, c.p);
    let ancient = p.ancient(f, false);
    p.allies.iter().any(|a| {
        p.allies_near(a.k.p, near(2000.0)).count() >= p.group()
            && (p
                .foe_towers
                .iter()
                .any(|t| tier(f, p, t.k, false) >= 2 && dist(t.k.p, a.k.p) <= near(2000.0))
                || ancient.is_some_and(|x| dist(x.p, a.k.p) <= near(3000.0)))
    })
}

pub fn think(b: &mut Beat, c: &Ctx, bot: &Bot, want: Want) {
    let (f, p) = (c.f, c.p);
    let pr = pressure(c);
    let tick = f.tick;
    let here = bot.k.p;
    let lane = want.target as u8;
    let l = &p.lanes[usize::from(lane)];
    // Where to stand along the lane, from the allied front.
    let range_units = bot.reach * 70.0;
    let mut delta = (bot.hp.min(0.7) * 800.0 - 500.0
        + remap(range_units, 300.0, 700.0, 0.0, -300.0))
    .clamp(-200.0, 250.0);
    let allies = p.allies_near(here, near(1600.0)).count();
    let enemies = p.foes_near(here, near(1600.0)).count();
    if allies < enemies {
        let r = p
            .foes_near(here, near(1600.0))
            .map(|e| e.reach * 70.0)
            .fold(0.0, f64::max);
        let lead = level_lead(c) > 1.0;
        delta = if enemies > allies || bot.hp < 0.3 {
            if lead && bot.hp > 0.4 {
                (-80.0 - 0.25 * r).max(-200.0)
            } else {
                (-120.0 - 0.35 * r).max(-300.0)
            }
        } else if lead && bot.hp > 0.5 {
            (-20.0 - 0.1 * r).max(-50.0)
        } else {
            (-50.0 - 0.2 * r).max(-100.0)
        };
    }
    let front = l.ours.unwrap_or_else(|| l.project(here).0);
    let spot = l.at(front + near(delta));
    // A tower shooting it: back behind the front.
    let creeps_here = p
        .ally_creeps
        .iter()
        .filter(|x| dist(x.k.p, here) <= near(1200.0))
        .count();
    if let Some(t) = p
        .foe_towers
        .iter()
        .filter(|t| !t.k.remembered && dist(t.k.p, here) <= near(1200.0) + t.reach - 10.0)
        .min_by(|a, b| dist(a.k.p, here).total_cmp(&dist(b.k.p, here)))
    {
        let secs = if creeps_here <= 2 { 4 } else { 2 };
        if t.target == Some(bot.k.id) || bot.hit_by_tower(tick, secs) {
            let five = t.dps * 5.0 - bot.regen * 5.0;
            if five / bot.health.max(1.0) > 0.15 || creeps_here > 2 {
                let back = l.at(front + near((delta - 200.0).min(-300.0)));
                let back = if dist(back, t.k.p) <= t.reach {
                    super::offset(t.k.p, p.home, t.reach + 3.0)
                } else {
                    back
                };
                super::go(b, bot.k, back, false, "Back out of the tower's fire");
                return;
            }
        }
    }
    // The enemy ancient: with allies or creeps on it.
    if let Some(a) = p.ancient(f, false)
        && !a.remembered
        && edge(f, bot.k, a) < near(1000.0)
    {
        let on = p.allies.iter().filter(|x| x.target == Some(a.id)).count();
        let creeps = p
            .ally_creeps
            .iter()
            .filter(|x| x.target == Some(a.id))
            .count();
        if on >= 2 || creeps >= 3 || p.allies_near(a.p, near(1600.0)).count() >= p.group() {
            super::attack(b, bot.k, a.id, false, "Take down the enemy ancient");
            return;
        }
    }
    // Clear the wave first: not creeps under a tower or past it.
    let tower = p
        .foe_towers
        .iter()
        .filter(|t| !t.k.remembered && dist(t.k.p, here) <= near(1200.0) + t.reach - 10.0)
        .min_by(|a, b| dist(a.k.p, here).total_cmp(&dist(b.k.p, here)));
    let wave: Vec<_> = p
        .foe_creeps
        .iter()
        .filter(|x| dist(x.k.p, here) <= near(1600.0))
        .filter(|x| {
            tower.is_none_or(|t| {
                dist(x.k.p, p.home) < dist(t.k.p, p.home) && dist(x.k.p, t.k.p) > t.reach
            })
        })
        .collect();
    if let Some(x) = super::weakest(c, bot, &wave) {
        super::attack(b, bot.k, x.id, false, "Clear the enemy wave");
        return;
    }
    // The structure that scores best, kept a while.
    let ancient = p.ancient(f, false).map(|k| k.id);
    let score = |k: &Known| -> f64 {
        if k.remembered || dist(here, k.p) > near(2600.0) {
            return f64::MAX;
        }
        // Not yet one another tower guards with nothing to tank it.
        let covered = p.foe_towers.iter().any(|t| {
            t.k.id != k.id && !t.k.remembered && dist(t.k.p, k.p) <= t.reach && p.tanks(t) < 2
        });
        if covered {
            return f64::MAX;
        }
        let shoots = p.foe_towers.iter().any(|t| t.k.id == k.id);
        let base = if Some(k.id) == ancient {
            1.8
        } else if !shoots {
            0.0
        } else if tier(f, p, k, false) >= 3 {
            0.5
        } else {
            2.0
        };
        base + 0.35 * (dist(here, k.p) / near(2000.0)) + 0.2 * (dist(k.p, spot) / near(2500.0))
    };
    let best = p
        .foe_structures
        .iter()
        .map(|k| (score(k), *k))
        .filter(|x| x.0 < f64::MAX)
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
    let current = p
        .foe_structures
        .iter()
        .find(|k| k.id == bot.plan.push_target)
        .map(|k| (score(k), *k))
        .filter(|x| x.0 < f64::MAX);
    let pick = match (current, best) {
        (Some(cur), Some(new)) if tick < bot.plan.push_lock || new.0 + 0.25 >= cur.0 => {
            Some((cur.1, false))
        }
        (_, Some(new)) => Some((new.1, true)),
        (Some(cur), None) => Some((cur.1, false)),
        (None, None) => None,
    };
    if let Some((s, fresh)) = pick {
        // A tower only while two allied creeps tank it, or in a push window with no enemy
        // hero by it and its fire on something else (OpenHyperAI hits towers freely and
        // backs off when shot; with these towers that fed heroes and lost tower fights).
        let tower = p.foe_towers.iter().find(|t| t.k.id == s.id);
        let tanked = tower.is_none_or(|t| {
            p.tanks(t) >= 2
                || pr.window
                    && p.foes_near(t.k.p, near(1600.0)).count() == 0
                    && t.target != Some(bot.k.id)
        });
        if tanked {
            let (id, until) = (
                s.id,
                if fresh {
                    tick + ticks(1) + ticks(1) / 5
                } else {
                    tick + ticks(1) * 3 / 5
                },
            );
            super::update_plan(b, bot.k.id, |x| {
                x.push_target = id;
                x.push_lock = until;
            });
            super::attack(b, bot.k, s.id, false, "Take down the enemy structure");
            return;
        }
    }
    let spot = if super::laning::safe(c, spot) {
        spot
    } else {
        super::laning::out_of_reach(c, spot)
    };
    super::go(b, bot.k, spot, true, "Push the lane with the allied wave");
}
