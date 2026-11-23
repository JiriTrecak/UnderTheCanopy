//! Retreat (OpenHyperAI's `mode_retreat_generic`). Its desire, in its order:
//!
//! - Low (under 30%) with two enemy heroes near and just hit by one: certain.
//! - Low on mana near home, not in a team fight: home to refill.
//! - At the fountain short of health or mana: stay.
//! - In the laning phase (or low) with creeps hitting it for more than 15% of its health
//!   over three seconds: out of the wave.
//! - "Should run" (above everything for a few seconds): next to the enemy fountain, diving
//!   a tower early or past it, chasing a healthy hero deep with no kill in sight early,
//!   caught alone by most of the enemy team.
//! - Otherwise `1 - (h + 1 - (1 - h)⁴) / 2` of its health and mana with five seconds'
//!   regeneration (h = 0.8 health + 0.2 mana), more for each enemy hero beyond its allies
//!   near (counting those seen in the last five seconds and a tower that would take half
//!   its health), more when the enemy is stronger, less far from home with nobody near,
//!   much less in the laning phase while no hero hits it (above 40% health; OpenHyperAI's
//!   25% fed heroes here), and a lot when an enemy tower targets it. Once it wins, it fades
//!   over a few seconds.
//!
//! Its think walks home (Valve's retreat goes to the fountain); each decision weighs it
//! again, so a hero pushed out of creep aggro is back in lane as soon as it is not wanted.

use super::{Bot, Ctx, Mode, Want, edge, far, laning_phase, near, permille, remap, seconds, ticks};
use crate::ai::{
    Beat,
    geography::{Pt, dist},
};

/// Whether `bot` stands in its fountain's restoration.
fn in_fountain(p: &super::picture::Picture, bot: &Bot) -> bool {
    dist(bot.k.p, p.fountain) <= p.fountain_reach - 1.0
}

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    let here = bot.k.p;
    let hp = bot.hp;
    let mp = bot.mp;
    let enemies = p.foes_near(here, near(1600.0)).count();
    let team_fight = p.fighting(here, near(1200.0)) >= 2;
    let stronger = p.stronger(here, near(1600.0));
    let want = |d: f64| Some(Want::new(Mode::Retreat, permille(d)));
    if hp < 0.3 && enemies >= 2 && bot.hit_by_hero(tick, 1) {
        return want(remap(hp, 0.5, 0.0, 0.75, 1.0));
    }
    let from_home = bot.from_home(p);
    if bot.max_mana > 0.0 && mp < 0.4 && from_home <= far(p, 4000.0) && !team_fight {
        return want(remap(hp, 0.9, 0.2, 0.75, 0.9));
    }
    if in_fountain(p, bot) && (hp <= 0.9 || bot.max_mana > 0.0 && mp <= 0.8) {
        return want(remap(hp, 0.9, 0.5, 0.75, 1.0));
    }
    let laning = laning_phase(tick, bot.worth);
    if laning || hp < 0.35 {
        let damage: f64 = p
            .foe_creeps
            .iter()
            .chain(&p.neutrals)
            .filter(|x| x.target == Some(bot.k.id) && dist(x.k.p, here) <= near(1200.0))
            .map(|x| super::dps_of(f, x.k, bot.k) * 3.0)
            .sum();
        if damage / (bot.health + bot.regen * 3.0) > 0.15 {
            return want(remap(hp, 0.9, 0.5, 0.75, 0.9));
        }
    }
    if bot.plan.run_until > tick {
        return Some(Want::new(Mode::Retreat, 1100));
    }
    if let Some(secs) = should_run(c, bot, enemies) {
        return Some(Want::new(Mode::Retreat, 1100).on(secs));
    }
    // Enemy heroes near: those in sight, or more seen within five seconds.
    let unseen =
        c.s.watch
            .iter()
            .filter(|w| w.hostile && w.died <= w.seen && w.seen + ticks(5) >= tick)
            .filter(|w| dist(crate::ai::geography::Pt::new(w.x, w.y), here) <= near(3200.0))
            .count();
    let mut foes = enemies.max(unseen) as f64;
    let towers_near = p
        .foe_towers
        .iter()
        .filter(|t| !t.k.remembered && dist(t.k.p, here) <= near(1200.0) + t.reach - 10.0)
        .collect::<Vec<_>>();
    for t in &towers_near {
        let shoots = t.target == Some(bot.k.id) || p.tanks(t) < 2;
        let five = t.dps * 5.0 - bot.regen * 5.0;
        if shoots && five / bot.health.max(1.0) >= 0.5 {
            foes += 1.0;
        }
    }
    let mut allies = p.allies_near(here, near(1600.0)).count() as f64;
    if laning
        && p.ally_towers.iter().any(|t| dist(t.k.p, here) <= t.reach)
        && p.foe_creeps
            .iter()
            .filter(|x| dist(x.k.p, here) <= near(1200.0))
            .count()
            <= 1
    {
        allies += 1.0;
    }
    let hp5 = (hp + bot.regen * 5.0 / bot.max_hp).min(1.0);
    let mp5 = if bot.max_mana > 0.0 {
        (mp + bot.mana_regen * 5.0 / bot.max_mana).min(1.0)
    } else {
        1.0
    };
    let health = hp5 * 0.8 + mp5 * 0.2;
    let low = 1.0 - health;
    let mut d = 1.0 - (health + 1.0 - low * low * low * low) / 2.0;
    let targeting = p.foes_on(bot.k.id).count() as f64;
    if foes > 0.0 {
        if foes > allies {
            d += (foes - allies) * (0.75 / 4.0);
            if laning {
                d += targeting * (0.75 / 4.0);
            }
        }
        if !stronger && foes >= allies {
            d += 0.25;
        }
    }
    if from_home > far(p, 4000.0) && foes == 0.0 && unseen == 0 && towers_near.is_empty() {
        d -= 0.25;
    }
    if laning
        && !bot.hit_by_hero(tick, 3)
        && hp > 0.4
        && from_home > far(p, 4000.0)
        && targeting == 0.0
    {
        d -= 0.75;
    }
    d += tower_targeted(c, bot, &towers_near, team_fight);
    // Once it won, a retreat fades over a few seconds rather than flipping back the moment
    // nothing hits it (Valve's frame-by-frame modes do not ping-pong at our pace).
    if bot.plan.mode == Mode::Retreat
        && bot.plan.desire > 500
        && bot.plan.desire <= 1000
        && hp5 < 0.7
    {
        d = d.max(f64::from(bot.plan.desire - 30) / 1000.0);
    }
    want(d.min(1.0))
}

/// OpenHyperAI's `RetreatWhenTowerTargetedDesire`: an enemy tower close by that targets it,
/// or a chase under it with no kill in five seconds; not in a team fight or a group push.
fn tower_targeted(c: &Ctx, bot: &Bot, towers: &[&super::picture::Tower], team_fight: bool) -> f64 {
    let (f, p) = (c.f, c.p);
    // OpenHyperAI stops at ten minutes; with one hero to a lane it holds until three
    // stand together.
    let grouped = p.allies_near(bot.k.p, near(1600.0)).count() >= p.group();
    if f.tick > ticks(10 * 60) && grouped || team_fight || bot.plan.mode == Mode::Push && grouped {
        return 0.0;
    }
    let Some(t) = towers
        .iter()
        .find(|t| dist(t.k.p, bot.k.p) <= near(800.0) + t.reach - 10.0)
    else {
        return 0.0;
    };
    if bot.going_on_someone()
        && let Some(e) = p.foes.iter().find(|e| e.k.id == bot.plan.target)
        && bot.dps(f, e.k) * 5.0 * 1.2 / f64::from(e.k.hp.unwrap_or(1).max(1)) < 0.88
    {
        return 0.9;
    }
    if t.target == Some(bot.k.id) {
        return 0.9;
    }
    0.0
}

/// OpenHyperAI's `ShouldRun`: seconds to run for, or none.
fn should_run(c: &Ctx, bot: &Bot, enemies: usize) -> Option<u32> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    let t = seconds(tick);
    let here = bot.k.p;
    let to_enemy_home = dist(here, p.enemy);
    if to_enemy_home < near(1000.0) {
        return Some(2);
    }
    if in_fountain(p, bot) && bot.plan.mode != Mode::Retreat && bot.hp + bot.mp < 1.7 {
        return Some(3);
    }
    let target = p.foes.iter().find(|e| e.k.id == bot.plan.target);
    if bot.level < 6
        && t > 30.0
        && t < 8.0 * 60.0
        && to_enemy_home < far(p, 8111.0)
        && let Some(e) = target
        && e.hp > 0.35
        && (edge(f, here_k(bot), e.k) > bot.reach + near(150.0)
            || bot.blow(f, e.k) * 2.33 < f64::from(e.k.hp.unwrap_or(0)))
    {
        return Some(3);
    }
    let foe_ancient = p.ancient(f, false).map_or(p.enemy, |k| k.p);
    let tower = p
        .foe_towers
        .iter()
        .filter(|tw| !tw.k.remembered && dist(tw.k.p, here) <= near(898.0) + tw.reach - 10.0)
        .min_by(|a, b| dist(a.k.p, here).total_cmp(&dist(b.k.p, here)));
    if let Some(tw) = tower
        && bot.level < 16
        && dist(here, foe_ancient) > near(2100.0)
        && dist(here, foe_ancient) < dist(tw.k.p, foe_ancient) - near(250.0)
    {
        match target {
            None if bot.plan.target == 0 => return Some(4),
            Some(e) if p.foes_alive() > 2 => {
                let helped = p.allies.iter().any(|a| {
                    a.k.id != bot.k.id
                        && a.target == Some(e.k.id)
                        && edge(f, a.k, e.k) <= a.reach + near(100.0)
                });
                if !helped {
                    return Some(3);
                }
            }
            _ => {}
        }
    }
    if bot.level <= 10 && (enemies > 0 || bot.health < 800.0) {
        let mid = bot.lane == 0;
        let short = near(if mid { 980.0 } else { 898.0 });
        let towers = || {
            p.foe_towers
                .iter()
                .filter(|tw| !tw.k.remembered && p.tanks(tw) < 2)
        };
        if (bot.level <= 5 || t < 5.0 * 60.0)
            && towers().any(|tw| dist(tw.k.p, here) <= short + tw.reach - 10.0)
        {
            return Some(2);
        }
        if bot.level <= 9
            && towers().any(|tw| tw.target == Some(bot.k.id))
            && p.allies_near(here, near(1600.0)).count() <= 1
        {
            return Some(2);
        }
    }
    // Alone against most of the enemy team (four of Dota's five; all three here).
    let alone = p.allies_near(here, near(1600.0)).count() <= 1;
    if alone
        && !matches!(bot.plan.mode, Mode::Laning | Mode::Retreat | Mode::TeamRoam)
        && (bot.level <= 1 || bot.level > 5)
        && bot.from_home(p) > near(1400.0)
    {
        let seen =
            c.s.watch
                .iter()
                .filter(|w| w.hostile && w.died <= w.seen && w.seen + ticks(2) >= tick)
                .filter(|w| dist(crate::ai::geography::Pt::new(w.x, w.y), here) <= near(1000.0))
                .count()
                .max(enemies);
        let caught = p.foes_near(here, near(700.0)).count() >= 2;
        if seen >= p.most_foes() && bot.plan.mode != Mode::Attack && !caught {
            return Some(4);
        }
        if (9..=17).contains(&bot.level) && seen >= 2 && !caught && !p.stronger(here, near(1600.0))
        {
            return Some(3);
        }
    }
    None
}

fn here_k<'f, 'a>(bot: &Bot<'f, 'a>) -> &'f crate::ai::frame::Known<'a> {
    bot.k
}

pub fn think(b: &mut Beat, c: &Ctx, bot: &Bot, want: Want) {
    let tick = b.f.tick;
    if want.target > 0 && bot.plan.run_until <= tick {
        let until = tick + ticks(want.target);
        super::update_plan(b, bot.k.id, |x| x.run_until = until);
    }
    let p = c.p;
    // Out of a fight toward the fountain; there it waits.
    if in_fountain(p, bot) {
        super::stand(b, bot.k, bot.k.p, "Heal at the fountain");
        return;
    }
    // Out of an enemy tower's fire first when on its home side (past it, the way home
    // runs by it anyway).
    let home_side = p
        .foe_towers_at(bot.k.p)
        .all(|t| dist(bot.k.p, p.home) < dist(t.k.p, p.home));
    if !super::laning::safe(c, bot.k.p) && home_side {
        let out = super::laning::out_of_reach(c, bot.k.p);
        super::go(b, bot.k, out, false, "Retreat out of the tower's fire");
        return;
    }
    let way = around(c, bot.k.p, p.heal_at);
    super::go(b, bot.k, way, false, "Retreat to the fountain");
}

/// Where to walk toward `to` from `from` without crossing an enemy tower's fire: past the
/// first tower (that no creeps tank) whose reach the straight way crosses, at its side;
/// else `to` itself.
pub fn around(c: &Ctx, from: Pt, to: Pt) -> Pt {
    let p = c.p;
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let len2 = dx * dx + dy * dy;
    if len2 < 1.0 {
        return to;
    }
    let len = len2.sqrt();
    let mut first: Option<(f64, Pt)> = None;
    for t in p.foe_towers.iter().filter(|t| p.tanks(t) < 2) {
        let (tx, ty) = (t.k.p.x - from.x, t.k.p.y - from.y);
        let s = ((tx * dx + ty * dy) / len2).clamp(0.0, 1.0);
        let q = Pt::new(from.x + dx * s, from.y + dy * s);
        let off = dist(q, t.k.p);
        let clear = t.reach + 2.0;
        if off >= clear || s <= 0.0 && dist(from, t.k.p) >= clear {
            continue;
        }
        // Beside the tower on the side the way passes (the hero's side when it runs
        // straight through), a little past its reach.
        let (nx, ny) = (-dy / len, dx / len);
        let side = (q.x - t.k.p.x) * nx + (q.y - t.k.p.y) * ny;
        let sign = if side.abs() > 0.1 {
            side.signum()
        } else if (from.x - t.k.p.x) * nx + (from.y - t.k.p.y) * ny >= 0.0 {
            1.0
        } else {
            -1.0
        };
        let w = Pt::new(
            t.k.p.x + nx * sign * (t.reach + 3.0),
            t.k.p.y + ny * sign * (t.reach + 3.0),
        );
        if first.is_none_or(|f| s < f.0) {
            first = Some((s, w));
        }
    }
    match first {
        // Close by the waypoint it walks on home.
        Some((_, w)) if dist(from, w) > 2.0 => w,
        _ => to,
    }
}
