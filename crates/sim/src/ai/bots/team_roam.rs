//! Team roam (OpenHyperAI's `mode_team_roam_generic`), its generic parts:
//!
//! - Help: the nearest allied hero within reach is being hit by an enemy hero (it engages
//!   the ally, or the ally lost health to a hero within two and a half seconds) and the
//!   numbers there hold: come and hit that enemy, the healthier the more wanted. A core in
//!   the laning phase helps only an ally close by.
//! - Last hit: an enemy creep in reach that its next blow kills (what the units engaging
//!   it deal before the blow lands counted), not under an enemy tower, where its side holds
//!   the numbers, outside a team fight: wanted above every other mode (1500), capped below
//!   an attack while laning or pushing (720), as OpenHyperAI caps it.
//! - Creeps at a structure: an enemy creep hitting an allied structure near (the one
//!   doing most damage to it first, a siege engine), wanted below a last hit.
//! - Towers: away from home while farming, pushing or defending, its side holding the
//!   numbers, an enemy structure in reach that its creeps tank (a tower not shooting it):
//!   hit it, the healthier the more wanted.

use super::{Bot, Ctx, Mode, Want, edge, laning_phase, near, permille, remap, ticks, will_kill};
use crate::ai::{Beat, geography::dist};

/// The desire to clear enemy creeps at an allied structure.
const SHELLING: i32 = 700;

pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let (f, p) = (c.f, c.p);
    let tick = f.tick;
    let here = bot.k.p;
    let laning = laning_phase(tick, bot.worth);
    let cap = |d: i32| {
        if (laning || bot.plan.mode == Mode::Push) && d > 900 {
            720
        } else {
            d
        }
    };
    // Help the nearest ally an enemy hero is hitting.
    let busy = bot.going_on_someone() || bot.retreating() && bot.plan.desire > 800;
    let ally = p
        .allies
        .iter()
        .filter(|a| a.k.id != bot.k.id && dist(a.k.p, here) <= near(3500.0))
        .min_by(|a, b| {
            dist(a.k.p, here)
                .total_cmp(&dist(b.k.p, here))
                .then(a.k.id.cmp(&b.k.id))
        });
    if let Some(a) = ally
        && !busy
        && a.hp > 0.2
        && bot.hp >= 0.3
        && (!laning || dist(a.k.p, here) <= near(1600.0))
    {
        let near_ally = p.allies_near(a.k.p, near(1200.0)).count();
        let foes_there = p.foes_near(a.k.p, near(1600.0)).count();
        let hit =
            c.s.watch
                .iter()
                .find(|w| w.id == a.k.id)
                .is_some_and(|w| w.by_hero > 0 && w.by_hero + ticks(5) / 2 >= tick);
        if near_ally + 1 >= foes_there {
            let enemy = p
                .foes_near(a.k.p, near(1600.0))
                .filter(|e| e.target == Some(a.k.id) || hit && edge(f, e.k, a.k) <= e.reach + 2.0)
                .filter(|e| p.foe_towers_at(e.k.p).all(|t| p.tanks(t) >= 2))
                .min_by(|x, y| x.k.hp.cmp(&y.k.hp).then(x.k.id.cmp(&y.k.id)));
            if let Some(e) = enemy {
                let d = permille(remap(bot.hp, 0.0, 0.5, 0.0, 0.98));
                return Some(Want::new(Mode::TeamRoam, cap(d)).on(e.k.id));
            }
        }
    }
    // The last hit.
    if bot.retreating() || p.fighting(here, near(1200.0)) >= 2 {
        return None;
    }
    if let Some(w) = last_hit(c, bot) {
        return Some(w.desire(cap(1500)));
    }
    // Enemy creeps shelling an allied structure (a siege engine first): kill them, as
    // Dota's bots clear the creeps at their towers.
    if bot.hp > 0.4 {
        let structures: Vec<u32> = p.ally_structures.iter().map(|k| k.id).collect();
        let shelling = p
            .foe_creeps
            .iter()
            .filter(|x| x.target.is_some_and(|t| structures.contains(&t)))
            .filter(|x| dist(x.k.p, here) <= near(1600.0))
            .filter(|x| p.foe_towers_at(x.k.p).all(|t| p.tanks(t) >= 2))
            .filter(|x| {
                p.foes_near(x.k.p, near(1200.0)).count()
                    <= p.allies_near(x.k.p, near(1200.0)).count()
            })
            .max_by(|a, b| {
                let hits = |x: &&super::picture::Body| {
                    x.target
                        .and_then(|t| f.get(t))
                        .map_or(0.0, |s| super::dps_of(f, x.k, s))
                };
                hits(a).total_cmp(&hits(b)).then(b.k.id.cmp(&a.k.id))
            });
        if let Some(x) = shelling {
            return Some(Want::new(Mode::TeamRoam, SHELLING).on(x.k.id));
        }
    }
    // OpenHyperAI's `ShouldAttackTowerCreep`: away from home in a mode that may (farming,
    // pushing, defending), its side holding the numbers, an enemy structure in reach that
    // its creeps tank: hit it.
    let may = matches!(
        bot.plan.mode,
        Mode::Farm
            | Mode::Push
            | Mode::Defend
            | Mode::Rune
            | Mode::Ward
            | Mode::Roam
            | Mode::TeamRoam
    );
    if may
        && bot.level > 2
        && bot.hp > 0.38
        && !bot.hit_by_hero(tick, 2)
        && bot.from_home(p) > super::far(p, 4600.0)
        && p.allies_near(here, near(2200.0)).count() >= p.foes_near(here, near(2000.0)).count()
    {
        let range = (bot.reach + near(150.0)).min(near(1250.0));
        let target = p
            .foe_structures
            .iter()
            .filter(|k| !k.remembered && edge(f, bot.k, k) <= range)
            .filter(|k| {
                let tower = p.foe_towers.iter().find(|t| t.k.id == k.id);
                let tanked = p
                    .ally_creeps
                    .iter()
                    .any(|x| x.lane.is_some() && dist(x.k.p, k.p) <= near(800.0));
                tanked
                    && tower.is_none_or(|t| t.target != Some(bot.k.id) && p.tanks(t) >= 2)
                    && p.foe_towers
                        .iter()
                        .filter(|t| {
                            t.k.id != k.id && !t.k.remembered && dist(t.k.p, here) <= t.reach
                        })
                        .all(|t| p.tanks(t) >= 2)
            })
            .min_by(|a, b| a.hp.cmp(&b.hp).then(a.id.cmp(&b.id)));
        if let Some(k) = target {
            let d = permille(remap(bot.hp, 0.0, 0.4, 0.0, 0.9));
            return Some(Want::new(Mode::TeamRoam, cap(d)).on(k.id));
        }
    }
    None
}

/// The last hit worth more than any mode.
struct LastHit(u32);

impl LastHit {
    fn desire(self, d: i32) -> Want {
        Want::new(Mode::TeamRoam, d).on(self.0)
    }
}

fn last_hit(c: &Ctx, bot: &Bot) -> Option<LastHit> {
    let (f, p) = (c.f, c.p);
    let here = bot.k.p;
    if !suited(c, bot) {
        return None;
    }
    let creep = p
        .foe_creeps
        .iter()
        .filter(|x| x.lane.is_some() && dist(x.k.p, here) <= near(1200.0))
        .filter(|x| edge(f, bot.k, x.k) <= bot.reach + near(300.0))
        .filter(|x| {
            p.foe_towers_at(here).next().is_none()
                && p.foe_towers
                    .iter()
                    .all(|t| t.k.remembered || dist(t.k.p, x.k.p) > t.reach || p.tanks(t) >= 2)
        })
        .filter(|x| {
            p.allies_near(x.k.p, near(1000.0)).count() >= p.foes_near(x.k.p, near(1000.0)).count()
        })
        .filter(|x| will_kill(c, x.k, bot.blow(f, x.k) - 1.0, bot.delay(f, x.k), bot.k.id))
        .min_by(|a, b| {
            dist(a.k.p, here)
                .total_cmp(&dist(b.k.p, here))
                .then(a.k.id.cmp(&b.k.id))
        })?;
    Some(LastHit(creep.k.id))
}

pub fn think(b: &mut Beat, c: &Ctx, bot: &Bot, want: Want) {
    let creep = c.p.foe_creeps.iter().any(|x| x.k.id == want.target);
    let structure = c.p.foe_structures.iter().any(|k| k.id == want.target);
    let why = if creep && want.desire == SHELLING {
        "Clear the creeps at the structure"
    } else if creep {
        "Last-hit an enemy creep"
    } else if structure {
        "Hit the tower the creeps tank"
    } else {
        "Help the ally under attack"
    };
    super::attack(b, bot.k, want.target, false, why);
}

/// OpenHyperAI's `IsModeSuitToHitCreep`: not low with something hitting it; and a support
/// leaves the last hits to a core within 800 units.
pub fn suited(c: &Ctx, bot: &Bot) -> bool {
    let p = c.p;
    // A support leaves the last hits to a core beside it.
    let core_near = bot.pos >= 4
        && p.allies.iter().any(|a| {
            a.k.id != bot.k.id
                && dist(a.k.p, bot.k.p) <= near(800.0)
                && super::roles::of(c.f, a.k.owner).pos <= 3
        });
    if core_near {
        return false;
    }
    let hit = p.foes_on(bot.k.id).count() > 0
        || p.foe_creeps.iter().any(|x| x.target == Some(bot.k.id))
        || p.foe_towers.iter().any(|t| t.target == Some(bot.k.id));
    !(bot.hp < 0.3 && hit)
}
