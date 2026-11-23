//! Laning (OpenHyperAI's `mode_laning_generic`): wanted most in the first minutes and less
//! as the hero levels, never while enemies stand at the base or a hero hurt it with the
//! enemy stronger. Its think lands last hits (stepping toward a creep that will soon be
//! one), denies allied creeps under half health, and otherwise stands behind the point
//! where the waves meet by the longest attack range near: its own, a quarter of a melee's
//! screen (250 units), or an enemy hero's, so neither creeps nor heroes reach it for free.

use super::{
    Bot, Ctx, Mode, Want, edge, far, near, offset, permille, push, seconds, stand, will_kill,
};
use crate::ai::{Beat, geography::dist};

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let p = c.p;
    let t = seconds(c.f.tick);
    // Enemies at the base: everyone else's business.
    let ancient = p.ancient(c.f, true).map_or(p.home, |k| k.p);
    let r = far(p, 3200.0);
    if p.foes_near(ancient, r).count() > 0
        || p.foe_creeps
            .iter()
            .filter(|e| dist(e.k.p, ancient) <= r)
            .count()
            >= 3
    {
        return Some(Want::new(Mode::Laning, 0));
    }
    if bot.hit_by_hero(c.f.tick, 5) && p.foes_near(bot.k.p, near(800.0)).count() > 0 {
        let lane = &p.lanes[usize::from(bot.lane)];
        let off = lane.front().map_or(f64::MAX, |s| dist(bot.k.p, lane.at(s)));
        if !p.stronger(bot.k.p, near(1200.0)) || off > near(700.0) && bot.hp < 0.7 {
            return Some(Want::new(Mode::Laning, 0));
        }
    }
    if push::team_deep(c) {
        return Some(Want::new(Mode::Laning, 0));
    }
    let lv = bot.level;
    let d = if t <= 10.0 {
        0.268
    } else if t <= 9.0 * 60.0 && lv <= 7 {
        0.446
    } else if t <= 12.0 * 60.0 && lv <= 11 {
        0.369
    } else if lv <= 14 && bot.worth < 7000 {
        0.2
    } else {
        0.01
    };
    Some(Want::new(Mode::Laning, permille(d)))
}

pub fn think(b: &mut Beat, c: &Ctx, bot: &Bot) {
    lane_play(b, c, bot, bot.lane);
}

/// Laning on `lane`: tower first, then last hits, denies and the stand behind the front.
pub fn lane_play(b: &mut Beat, c: &Ctx, bot: &Bot, lane: u8) {
    let (f, p) = (c.f, c.p);
    let hero = bot.k;
    // Never under an enemy tower its creeps do not tank.
    if !safe(c, hero.p) {
        let to = out_of_reach(c, hero.p);
        super::go(b, hero, to, false, "Step out of the tower's reach");
        return;
    }
    if let Some((creep, approach)) = last_hit(c, bot) {
        if approach && edge(f, hero, creep) > bot.reach * 0.8 {
            super::go(b, hero, creep.p, false, "Step up for a last hit");
        } else {
            super::attack(b, hero, creep.id, false, "Last-hit an enemy creep");
        }
        return;
    }
    if let Some(creep) = deny(c, bot) {
        super::attack(b, hero, creep.id, true, "Deny an allied creep");
        return;
    }
    let l = &p.lanes[usize::from(lane)];
    let Some(front) = l.front() else {
        // No wave out: wait behind the lane's outermost allied tower.
        let post = p
            .outer_tower(lane)
            .map_or(p.home, |t| offset(t.k.p, p.home, 3.0));
        stand(b, hero, post, "Wait for the next wave");
        return;
    };
    // No enemy hero near: OpenHyperAI's carry farms then, hitting a creep two blows kill
    // (the next is the last hit), and stands within its own reach of the front.
    let threatened = p.foes_near(hero.p, near(1600.0)).count() > 0;
    if !threatened && let Some(creep) = two_hits(c, bot) {
        super::attack(b, hero, creep.id, false, "Ready a last hit");
        return;
    }
    let longest = p
        .foes_near(hero.p, near(1600.0))
        .map(|e| e.reach)
        .fold(bot.reach.max(near(250.0)), f64::max);
    let back = if threatened {
        longest + bot.radius + 1.0
    } else {
        bot.reach * 0.75 + bot.radius
    };
    let at = l.at(front - back);
    let at = if safe(c, at) { at } else { out_of_reach(c, at) };
    stand(b, hero, at, "Stand behind the creep front");
}

/// OpenHyperAI's `GetBestLastHitCreep`: an enemy lane creep a blow kills, or (to step
/// toward) one a blow and seven tenths would; never under an enemy tower nobody tanks.
pub fn last_hit<'f, 'a>(
    c: &Ctx<'_, 'f, 'a>,
    bot: &Bot,
) -> Option<(&'f crate::ai::frame::Known<'a>, bool)> {
    let f = c.f;
    if !super::team_roam::suited(c, bot) {
        return None;
    }
    let mut approach = None;
    let mut creeps: Vec<_> =
        c.p.foe_creeps
            .iter()
            .filter(|x| x.lane.is_some() && dist(x.k.p, bot.k.p) <= near(800.0) + bot.reach)
            .filter(|x| safe(c, x.k.p) && clear_of_towers(c, x.k.p))
            .collect();
    creeps.sort_by(|a, b| {
        dist(a.k.p, bot.k.p)
            .total_cmp(&dist(b.k.p, bot.k.p))
            .then(a.k.id.cmp(&b.k.id))
    });
    for x in creeps {
        let blow = bot.blow(f, x.k);
        let delay = bot.delay(f, x.k);
        if will_kill(c, x.k, blow, delay, bot.k.id) {
            return Some((x.k, false));
        }
        if approach.is_none() && will_kill(c, x.k, blow * 1.7, delay, bot.k.id) {
            approach = Some(x.k);
        }
    }
    approach.map(|k| (k, true))
}

/// OpenHyperAI's carry rule: an enemy lane creep in reach that two of its blows kill, out
/// of tower fire.
pub fn two_hits<'f, 'a>(c: &Ctx<'_, 'f, 'a>, bot: &Bot) -> Option<&'f crate::ai::frame::Known<'a>> {
    let f = c.f;
    if !super::team_roam::suited(c, bot) {
        return None;
    }
    c.p.foe_creeps
        .iter()
        .filter(|x| x.lane.is_some() && edge(f, bot.k, x.k) <= bot.reach + 1.0)
        .filter(|x| safe(c, x.k.p))
        .filter(|x| {
            will_kill(
                c,
                x.k,
                bot.blow(f, x.k) * 2.0,
                bot.delay(f, x.k) + bot.cycle,
                bot.k.id,
            )
        })
        .min_by(|a, b| a.k.hp.cmp(&b.k.hp).then(a.k.id.cmp(&b.k.id)))
        .map(|x| x.k)
}

/// OpenHyperAI's `GetBestDenyCreep`: an allied creep under half health a blow kills.
fn deny<'f, 'a>(c: &Ctx<'_, 'f, 'a>, bot: &Bot) -> Option<&'f crate::ai::frame::Known<'a>> {
    let f = c.f;
    c.p.ally_creeps
        .iter()
        .filter(|x| x.k.owner != f.me && x.lane.is_some() && x.hp < 0.49)
        .filter(|x| {
            // The rules refuse a deny above their share of health (D221).
            f.input
                .state
                .entities
                .get(crate::entity::EntityId(x.k.id))
                .is_some_and(|e| !crate::combat::deny_blocked(f.catalog(), f.input.state, false, e))
        })
        .filter(|x| dist(x.k.p, bot.k.p) <= near(1200.0).min(bot.reach + 4.0))
        .filter(|x| {
            let delay = bot.delay(f, x.k);
            will_kill(c, x.k, bot.blow(f, x.k), delay, bot.k.id)
        })
        .min_by(|a, b| a.k.hp.cmp(&b.k.hp).then(a.k.id.cmp(&b.k.id)))
        .map(|x| x.k)
}

/// OpenHyperAI's last-hit rule: no creep within 750 units of an enemy tower's edge (its
/// fire turns to whoever lands the blow beside it).
pub fn clear_of_towers(c: &Ctx, at: crate::ai::geography::Pt) -> bool {
    c.p.foe_towers
        .iter()
        .all(|t| t.k.remembered || dist(t.k.p, at) > t.reach - 10.0 + near(750.0))
}

/// Allied creeps that tank a tower for a hero.
const TANKS: usize = 2;

/// Whether a hero may stand at `at`: no enemy tower reaches it, or each that does has
/// creeps of ours to shoot.
pub fn safe(c: &Ctx, at: crate::ai::geography::Pt) -> bool {
    c.p.foe_towers_at(at).all(|t| c.p.tanks(t) >= TANKS)
}

/// `at` moved out of the reach of every enemy tower it is unsafe under.
pub fn out_of_reach(c: &Ctx, at: crate::ai::geography::Pt) -> crate::ai::geography::Pt {
    let p = c.p;
    let mut q = at;
    for t in &p.foe_towers {
        if t.k.remembered || dist(q, t.k.p) > t.reach || p.tanks(t) >= TANKS {
            continue;
        }
        let from = if dist(q, t.k.p) > 0.5 {
            q
        } else {
            offset(t.k.p, p.home, 1.0)
        };
        let (ux, uy) = super::toward(t.k.p, from);
        q = crate::ai::geography::Pt::new(
            t.k.p.x + ux * (t.reach + 2.0),
            t.k.p.y + uy * (t.reach + 2.0),
        );
    }
    q
}
