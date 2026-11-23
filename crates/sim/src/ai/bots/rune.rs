//! Power-ups (OpenHyperAI's `mode_rune_generic`, its power runes): only the teammate
//! nearest a power-up goes for it, never against more enemies than allies near or when a
//! hero just hit it hurt, not while the team pushes deep or the base is attacked, not when
//! an enemy hero is nearer it. Its desire is scaled by distance (a core outside the early
//! game wants it more) and by health. Spots where power-ups were seen are remembered; a
//! spot out of sight is visited shortly before the next one may be there (Dota's power
//! runes come every two minutes) by its nearest teammate.

use super::{Bot, Ctx, Mode, Spot, Want, early, far, late, near, permille, remap, seconds};
use crate::ai::{
    Beat,
    geography::{Pt, dist},
};

/// A power-up spot is this close to a power-up seen (cells).
const SAME: f64 = 3.0;

/// Remembers the power-ups in sight and the spots seen empty.
pub fn remember(b: &mut Beat, p: &super::Picture) {
    let f = b.f;
    let tick = f.tick;
    let spots = &mut b.s.heroes.spots;
    for u in &p.power_ups {
        match spots
            .iter_mut()
            .find(|s| dist(Pt::new(s.x, s.y), u.p) <= SAME)
        {
            Some(s) => s.seen = tick,
            None => spots.push(Spot {
                x: u.p.x,
                y: u.p.y,
                seen: tick,
                gone: 0,
            }),
        }
    }
    for s in spots.iter_mut() {
        let at = Pt::new(s.x, s.y);
        if s.seen != tick && f.visible(at) {
            s.gone = tick;
        }
    }
}

/// OpenHyperAI's `GetScaledDesire`.
fn scaled(c: &Ctx, bot: &Bot, base: f64, d: f64, max_d: f64) -> f64 {
    let p = c.p;
    let cap = if d > far(p, 2000.0) && (late(c.f.tick) || dist(bot.k.p, p.enemy) < far(p, 5500.0)) {
        0.55
    } else if d > far(p, 1200.0) {
        0.85
    } else {
        0.92
    };
    let mut x = (base * remap(d, 0.0, max_d, 1.0, 0.5)).clamp(0.0, cap);
    if bot.hp < 0.6 {
        x = remap(bot.hp, 0.0, 0.8, 0.0, x);
    }
    x
}

/// Whether `bot` is the teammate nearest `at`.
fn nearest(c: &Ctx, bot: &Bot, at: Pt) -> bool {
    let mine = dist(bot.k.p, at);
    !c.p.allies.iter().any(|a| {
        a.k.id != bot.k.id
            && (dist(a.k.p, at) < mine || dist(a.k.p, at) == mine && a.k.id < bot.k.id)
    })
}

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    let here = bot.k.p;
    let enemies = p.foes_near(here, near(1600.0)).count();
    if enemies > 0
        && (enemies > p.allies_near(here, near(1600.0)).count()
            || bot.hit_by_hero(tick, 2) && bot.hp < 0.7)
    {
        return None;
    }
    let ancient = p.ancient(f, true).map_or(p.home, |k| k.p);
    if super::push::team_deep(c) || p.foes_near(ancient, far(p, 3200.0)).count() > 0 {
        return None;
    }
    let core_time = !early(tick) && bot.core();
    // In sight: the nearest it is the teammate nearest to.
    let seen = p
        .power_ups
        .iter()
        .filter(|u| nearest(c, bot, u.p))
        .min_by(|a, b| {
            dist(a.p, here)
                .total_cmp(&dist(b.p, here))
                .then(a.id.cmp(&b.id))
        });
    if let Some(u) = seen {
        let d = dist(here, u.p);
        let theirs = p
            .foes
            .iter()
            .any(|e| dist(e.k.p, u.p) + near(300.0) < d && dist(e.k.p, u.p) <= near(1600.0));
        if theirs && d > near(600.0) {
            return None;
        }
        let base = if core_time { 0.75 } else { 0.5 };
        let x = scaled(c, bot, base, d, far(p, 4000.0));
        return Some(Want::new(Mode::Rune, permille(x)).on(u.id).at(u.p));
    }
    // A spot out of sight, shortly before the next power-up.
    let cycle = seconds(tick) % 120.0;
    if seconds(tick) > 113.0 && cycle > 105.0 {
        let spot = c
            .s
            .spots
            .iter()
            .map(|s| Pt::new(s.x, s.y))
            .filter(|&at| !f.visible(at) && nearest(c, bot, at) && dist(here, at) <= far(p, 2400.0))
            .min_by(|a, b| dist(*a, here).total_cmp(&dist(*b, here)));
        if let Some(at) = spot {
            let x = scaled(c, bot, 0.5, dist(here, at), near(1600.0));
            return Some(Want::new(Mode::Rune, permille(x)).at(at));
        }
    }
    None
}

pub fn think(b: &mut Beat, _c: &Ctx, bot: &Bot, want: Want) {
    let f = b.f;
    if want.target != 0 {
        if matches!(f.order(bot.k), Some(crate::orders::Order::Pickup { target: t }) if t.0 == want.target)
        {
            return;
        }
        b.emit(
            crate::action::Action::Pickup {
                actor: bot.k.id,
                target: want.target,
                append: None,
            },
            "Take the power-up",
        );
        return;
    }
    if let Some(at) = want.at {
        super::stand(b, bot.k, at, "Wait at the power-up spot");
    }
}
