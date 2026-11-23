//! What a hero bot knows this decision, sorted out once for all of its player's heroes:
//! heroes, lane creeps, camp creatures and structures in its team's sight (structures also
//! as remembered), what each seen unit is engaging (a swing or a chase is visible), the
//! towers with their reach, and the three lanes with each side's creep front on them.
//! Nothing here sees through fog.

use super::{HeroPlay, ticks};
use crate::{
    ai::{
        frame::{Frame, Known},
        geography::{Pt, dist},
    },
    teams::Relation,
};
use canopy_content::{game::Kind, items::ItemEffect, placement::Owner};

/// A creep further than this from its lane's path (cells) is on none.
const OFF_LANE: f64 = 24.0;
/// Towers within this share of the way from home to the enemy guard the base, not a lane.
const BASE: f64 = 0.12;
/// Structures and creeps within this share of the span from the line between the homes
/// are the middle lane's.
const MIDDLE: f64 = 0.07;

/// Each side's foremost creep on a lane: how far out, and where.
type Fronts = (Option<(f64, Pt)>, Option<(f64, Pt)>);

/// A seen hero.
#[derive(Clone, Copy)]
pub struct Hero<'f, 'a> {
    pub k: &'f Known<'a>,
    /// What it engages.
    pub target: Option<u32>,
    /// Share of its health.
    pub hp: f64,
    pub level: u32,
    /// Its weapon's reach between bodies (cells).
    pub reach: f64,
    /// Fighting strength with its spells ([`might`]).
    pub power: f64,
}

/// A seen creep or camp creature.
#[derive(Clone, Copy)]
pub struct Body<'f, 'a> {
    pub k: &'f Known<'a>,
    pub target: Option<u32>,
    pub hp: f64,
    pub reach: f64,
    /// The lane it walks, if any.
    pub lane: Option<u8>,
}

/// A structure that shoots: its reach from its centre, strength and target.
#[derive(Clone, Copy)]
pub struct Tower<'f, 'a> {
    pub k: &'f Known<'a>,
    pub reach: f64,
    pub power: f64,
    /// Damage per second of its gun, before armour.
    pub dps: f64,
    pub target: Option<u32>,
    pub lane: u8,
}

/// One lane: its path from home to the enemy's home through the towers known on it, and
/// how far along it each side's creeps stand.
#[derive(Clone, Default)]
pub struct Lane {
    pub path: Vec<Pt>,
    /// The allied wave's foremost creep, as a distance along the path.
    pub ours: Option<f64>,
    /// The enemy wave's foremost creep (the one nearest home), along the path.
    pub theirs: Option<f64>,
}

impl Lane {
    /// The point `s` cells along the path.
    pub fn at(&self, s: f64) -> Pt {
        let mut left = s.max(0.0);
        for w in self.path.windows(2) {
            let d = dist(w[0], w[1]);
            if left <= d && d > 0.0 {
                let t = left / d;
                return Pt::new(
                    w[0].x + (w[1].x - w[0].x) * t,
                    w[0].y + (w[1].y - w[0].y) * t,
                );
            }
            left -= d;
        }
        self.path.last().copied().unwrap_or_default()
    }

    /// Where `p` lies along the path, and how far off it.
    pub fn project(&self, p: Pt) -> (f64, f64) {
        let mut best = (0.0, f64::MAX);
        let mut base = 0.0;
        for w in self.path.windows(2) {
            let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 {
                (((p.x - w[0].x) * dx + (p.y - w[0].y) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let q = Pt::new(w[0].x + dx * t, w[0].y + dy * t);
            let off = dist(p, q);
            let len = len2.sqrt();
            if off < best.1 {
                best = (base + t * len, off);
            }
            base += len;
        }
        best
    }

    /// The front where the waves meet, as OpenHyperAI's lane front: the allied front, or the
    /// enemy's when it stands nearer home; none with neither wave out.
    pub fn front(&self) -> Option<f64> {
        match (self.ours, self.theirs) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    pub fn length(&self) -> f64 {
        self.path.windows(2).map(|w| dist(w[0], w[1])).sum()
    }
}

/// A power-up lying in sight (an item taken on pickup).
#[derive(Clone, Copy)]
pub struct PowerUp {
    pub id: u32,
    pub p: Pt,
}

pub struct Picture<'f, 'a> {
    pub tick: u32,
    pub home: Pt,
    pub enemy: Pt,
    /// Home to the enemy's home (cells): map-scale distances are measured against it.
    pub span: f64,
    /// Own and allied heroes in sight (the player's own among them).
    pub allies: Vec<Hero<'f, 'a>>,
    pub foes: Vec<Hero<'f, 'a>>,
    pub ally_creeps: Vec<Body<'f, 'a>>,
    pub foe_creeps: Vec<Body<'f, 'a>>,
    /// Hostile camp creatures in sight.
    pub neutrals: Vec<Body<'f, 'a>>,
    pub ally_towers: Vec<Tower<'f, 'a>>,
    pub foe_towers: Vec<Tower<'f, 'a>>,
    /// Allied structures in sight.
    pub ally_structures: Vec<&'f Known<'a>>,
    /// Enemy structures in sight or remembered.
    pub foe_structures: Vec<&'f Known<'a>>,
    pub lanes: [Lane; 3],
    pub power_ups: Vec<PowerUp>,
    /// Enemy heroes known to the player (seen at any time), and how many of them are down.
    pub foes_known: usize,
    pub foes_down: usize,
    /// Hero seats on the player's side ([`super::roles`]).
    pub team: usize,
    /// Where heroes heal: within `fountain_reach` of `fountain` (a friendly spring by home),
    /// at `heal_at`.
    pub fountain: Pt,
    pub fountain_reach: f64,
    pub heal_at: Pt,
}

impl<'f, 'a> Picture<'f, 'a> {
    pub fn new(f: &'f Frame<'a>, s: &HeroPlay, home: Pt) -> Self {
        let teams = f.input.senses().teams;
        let enemy = enemy_home(f, home);
        let mut p = Picture {
            tick: f.tick,
            home,
            enemy,
            span: dist(home, enemy).max(1.0),
            allies: Vec::new(),
            foes: Vec::new(),
            ally_creeps: Vec::new(),
            foe_creeps: Vec::new(),
            neutrals: Vec::new(),
            ally_towers: Vec::new(),
            foe_towers: Vec::new(),
            ally_structures: Vec::new(),
            foe_structures: Vec::new(),
            lanes: Default::default(),
            power_ups: Vec::new(),
            foes_known: 0,
            foes_down: 0,
            team: super::roles::seats(f, f.me).len().max(1),
            fountain: home,
            fountain_reach: 3.0,
            heal_at: home,
        };
        // The fountain: the spring by home that restores friends (a map's own).
        if let Some((k, reach)) = f
            .all
            .iter()
            .filter(|k| k.hostile != Some(true) && dist(k.p, home) <= p.span * 0.15)
            .filter_map(|k| {
                let d = f.def(k);
                let r = d.restoration.as_ref()?;
                let half = d
                    .footprint
                    .as_ref()
                    .map_or(0.0, |fp| f64::from(fp.width.min(fp.depth)) / 2.0);
                Some((k, r.radius + half))
            })
            .min_by(|a, b| {
                dist(a.0.p, home)
                    .total_cmp(&dist(b.0.p, home))
                    .then(a.0.id.cmp(&b.0.id))
            })
        {
            p.fountain = k.p;
            p.fountain_reach = reach;
            let inside = (reach - 2.0).max(0.0).min(dist(k.p, home));
            let (ux, uy) = super::toward(k.p, home);
            p.heal_at = Pt::new(k.p.x + ux * inside, k.p.y + uy * inside);
        }
        // Tower crews: what each shooting structure engages.
        let mut crews: Vec<(u32, u32)> = Vec::new();
        for k in &f.all {
            if let (Some(b), Some(t)) = (k.lookout(), k.engaging()) {
                crews.push((b, t));
            }
        }
        let mut towers: Vec<(Tower, bool)> = Vec::new();
        for k in &f.all {
            if k.item && !k.remembered && power_up(f, k) {
                p.power_ups.push(PowerUp { id: k.id, p: k.p });
            }
            if !k.alive() || k.hp.is_none() {
                continue;
            }
            let d = f.def(k);
            let relation = teams.relation(f.me, k.owner);
            let friend = matches!(relation, Relation::Own | Relation::Ally);
            if k.unit {
                if k.remembered || k.contained {
                    continue;
                }
                let target = k.engaging();
                let hp = share(f, k);
                let reach = d.behaviors.combat.as_ref().map_or(0.0, |c| c.range);
                if d.is_hero() && !k.image() {
                    let h = Hero {
                        k,
                        target,
                        hp,
                        level: f.stats(k).map_or(1, |s| s.level),
                        reach,
                        power: might(f, k),
                    };
                    if friend {
                        p.allies.push(h);
                    } else if k.hostile == Some(true) {
                        p.foes.push(h);
                    }
                } else if d.behaviors.combat.is_some() {
                    let b = Body {
                        k,
                        target,
                        hp,
                        reach,
                        lane: None,
                    };
                    if k.owner == Owner::Nobody {
                        if k.hostile == Some(true) {
                            p.neutrals.push(b);
                        }
                    } else if friend {
                        p.ally_creeps.push(b);
                    } else if relation == Relation::Enemy {
                        p.foe_creeps.push(b);
                    }
                }
            } else if d.kind == Kind::Building && k.owner != Owner::Nobody && !k.construction {
                let lane = bearing(home, enemy, k.p);
                let tower = shooter(f, k).map(|(reach, power, dps)| Tower {
                    k,
                    reach,
                    power,
                    dps,
                    target: crews.iter().find(|c| c.0 == k.id).map(|c| c.1),
                    lane,
                });
                if friend && !k.remembered {
                    p.ally_structures.push(k);
                    if let Some(t) = tower {
                        towers.push((t, true));
                        p.ally_towers.push(t);
                    }
                } else if relation == Relation::Enemy {
                    p.foe_structures.push(k);
                    if let Some(t) = tower {
                        towers.push((t, false));
                        p.foe_towers.push(t);
                    }
                }
            }
        }
        // Each lane's path: home, its allied towers outward (the base's own towers, shared
        // by every lane, left out), on to where the waves meet, the enemy towers known past
        // that, the enemy's home. Side lanes bend: what lies past the outermost allied tower
        // is measured straight from it.
        let base = p.span * BASE;
        for (l, lane) in p.lanes.iter_mut().enumerate() {
            let mut stops: Vec<(f64, Pt)> = towers
                .iter()
                .filter(|(t, ours)| *ours && usize::from(t.lane) == l && dist(home, t.k.p) > base)
                .map(|(t, _)| (dist(home, t.k.p) - dist(enemy, t.k.p), t.k.p))
                .collect();
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            lane.path.push(home);
            lane.path.extend(stops.into_iter().map(|s| s.1));
        }
        let mut fronts: [Fronts; 3] = [(None, None); 3];
        for (side, creeps) in [(true, &mut p.ally_creeps), (false, &mut p.foe_creeps)] {
            for c in creeps.iter_mut() {
                let lane = bearing(home, enemy, c.k.p);
                let (along, off) = outward(&p.lanes[usize::from(lane)].path, c.k.p);
                if off > OFF_LANE {
                    continue;
                }
                c.lane = Some(lane);
                let slot = &mut fronts[usize::from(lane)];
                if side {
                    if slot.0.is_none_or(|x| along > x.0) {
                        slot.0 = Some((along, c.k.p));
                    }
                } else if slot.1.is_none_or(|x| along < x.0) {
                    slot.1 = Some((along, c.k.p));
                }
            }
        }
        for (l, lane) in p.lanes.iter_mut().enumerate() {
            let (ours, theirs) = fronts[l];
            lane.ours = ours.map(|x| x.0);
            lane.theirs = theirs.map(|x| x.0);
            let meet = match (ours, theirs) {
                (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
                (a, b) => a.or(b),
            };
            let reach = outward(&lane.path, enemy).0;
            let mut beyond: Vec<(f64, Pt)> = towers
                .iter()
                .filter(|(t, ours)| !*ours && usize::from(t.lane) == l)
                .map(|(t, _)| (outward(&lane.path, t.k.p).0, t.k.p))
                .collect();
            if let Some(m) = meet {
                beyond.retain(|t| t.0 > m.0);
                beyond.push(m);
            }
            beyond.sort_by(|a, b| a.0.total_cmp(&b.0));
            lane.path
                .extend(beyond.into_iter().filter(|x| x.0 < reach).map(|x| x.1));
            lane.path.push(enemy);
        }
        // Enemy heroes ever seen, and those down: seen dying and not seen alive since.
        p.foes_known = s.watch.iter().filter(|w| w.hostile).count();
        p.foes_down = s
            .watch
            .iter()
            .filter(|w| w.hostile && w.died > w.seen && w.died + ticks(respawn(w.level)) > f.tick)
            .count();
        p
    }

    /// A group in OpenHyperAI's sense: three of Dota's five, so three-fifths of the side,
    /// never fewer than three.
    pub fn group(&self) -> usize {
        (self.team * 3).div_ceil(5).max(3)
    }

    /// Most of the enemy team: three-fifths of those known, never fewer than three.
    pub fn most_foes(&self) -> usize {
        (self.foes_known * 3).div_ceil(5).max(3)
    }

    /// Enemy heroes alive (known and not down), at least one while any is known.
    pub fn foes_alive(&self) -> usize {
        self.foes_known.saturating_sub(self.foes_down)
    }

    /// The enemy towers whose reach covers `at`.
    pub fn foe_towers_at(&self, at: Pt) -> impl Iterator<Item = &Tower<'f, 'a>> {
        self.foe_towers
            .iter()
            .filter(move |t| !t.k.remembered && dist(t.k.p, at) <= t.reach)
    }

    /// Allied creeps inside `t`'s reach (they draw its fire).
    pub fn tanks(&self, t: &Tower) -> usize {
        self.ally_creeps
            .iter()
            .filter(|c| dist(c.k.p, t.k.p) <= t.reach - 0.5)
            .count()
    }

    /// Allied heroes within `r` of `at` (the bot itself among them when there).
    pub fn allies_near(&self, at: Pt, r: f64) -> impl Iterator<Item = &Hero<'f, 'a>> {
        self.allies.iter().filter(move |h| dist(h.k.p, at) <= r)
    }

    pub fn foes_near(&self, at: Pt, r: f64) -> impl Iterator<Item = &Hero<'f, 'a>> {
        self.foes.iter().filter(move |h| dist(h.k.p, at) <= r)
    }

    /// OpenHyperAI's `WeAreStronger`: the summed strength of allied heroes within `r` of `at`
    /// (with allied towers close by) against the enemy heroes' there.
    pub fn stronger(&self, at: Pt, r: f64) -> bool {
        let towers: f64 = self
            .ally_towers
            .iter()
            .filter(|t| dist(t.k.p, at) <= super::near(600.0) + t.reach - 10.0)
            .map(|t| t.power)
            .sum();
        let ours: f64 = self
            .allies_near(at, r)
            .filter(|h| h.hp > 0.1)
            .map(|h| h.power)
            .sum::<f64>()
            + towers;
        let theirs: f64 = self
            .foes_near(at, r)
            .filter(|h| h.hp > 0.1)
            .map(|h| h.power)
            .sum();
        ours > theirs
    }

    /// The enemy heroes engaging `id` (attacking or chasing it).
    pub fn foes_on(&self, id: u32) -> impl Iterator<Item = &Hero<'f, 'a>> {
        self.foes.iter().filter(move |h| h.target == Some(id))
    }

    /// Whether some allied hero (`but` aside) engages an enemy hero within `r` of `at`
    /// (OpenHyperAI's team fight: two or more allies in attack mode).
    pub fn fighting(&self, at: Pt, r: f64) -> usize {
        self.allies_near(at, r)
            .filter(|a| {
                a.target
                    .is_some_and(|t| self.foes.iter().any(|e| e.k.id == t))
            })
            .count()
    }

    /// OpenHyperAI's `GetTeamFightLocation`: the centre of the allies fighting where two or
    /// more of them engage enemy heroes and two or more enemy heroes stand.
    pub fn fight_location(&self) -> Option<Pt> {
        let r = super::near(1500.0);
        for a in &self.allies {
            if self.fighting(a.k.p, r) >= 2
                && self.foes_near(a.k.p, super::near(1400.0)).count() >= 2
            {
                let fighters: Vec<Pt> = self
                    .allies_near(a.k.p, super::near(1400.0))
                    .filter(|x| {
                        x.target
                            .is_some_and(|t| self.foes.iter().any(|e| e.k.id == t))
                    })
                    .map(|x| x.k.p)
                    .collect();
                let n = fighters.len().max(1) as f64;
                return Some(Pt::new(
                    fighters.iter().map(|p| p.x).sum::<f64>() / n,
                    fighters.iter().map(|p| p.y).sum::<f64>() / n,
                ));
            }
        }
        None
    }

    /// A side's ancient (OpenHyperAI's): its sturdiest structure by its home, the nearest
    /// among equals; none when none is known there.
    pub fn ancient(&self, f: &Frame, ours: bool) -> Option<&'f Known<'a>> {
        let (list, home) = if ours {
            (&self.ally_structures, self.home)
        } else {
            (&self.foe_structures, self.enemy)
        };
        let by_home = self.span * 0.15;
        list.iter()
            .copied()
            .filter(|k| dist(k.p, home) <= by_home)
            .max_by(|a, b| {
                f.max_hp(a)
                    .cmp(&f.max_hp(b))
                    .then(dist(b.p, home).total_cmp(&dist(a.p, home)))
                    .then(b.id.cmp(&a.id))
            })
    }

    /// The outermost allied tower of `lane` (furthest from home), if any stands.
    pub fn outer_tower(&self, lane: u8) -> Option<&Tower<'f, 'a>> {
        self.ally_towers
            .iter()
            .filter(|t| t.lane == lane)
            .max_by(|a, b| {
                (dist(a.k.p, self.home) - dist(a.k.p, self.enemy))
                    .total_cmp(&(dist(b.k.p, self.home) - dist(b.k.p, self.enemy)))
                    .then(b.k.id.cmp(&a.k.id))
            })
    }

    /// The enemy structure of `lane` nearest our side (its outermost), if any is known.
    pub fn foe_outer(&self, f: &Frame, lane: u8) -> Option<&'f Known<'a>> {
        let ancient = self.ancient(f, false).map(|k| k.id);
        self.foe_structures
            .iter()
            .copied()
            .filter(|k| bearing(self.home, self.enemy, k.p) == lane && Some(k.id) != ancient)
            .min_by(|a, b| {
                (dist(a.p, self.home) - dist(a.p, self.enemy))
                    .total_cmp(&(dist(b.p, self.home) - dist(b.p, self.enemy)))
                    .then(a.id.cmp(&b.id))
            })
    }
}

/// The enemy's home: the start farthest from ours.
fn enemy_home(f: &Frame, home: Pt) -> Pt {
    f.geo
        .starts
        .iter()
        .copied()
        .max_by(|a, b| dist(*a, home).total_cmp(&dist(*b, home)))
        .unwrap_or(home)
}

/// Which lane a point lies in, seen from home toward the enemy: 0 the middle (near the line
/// between the homes), 1 left of it, 2 right.
pub fn bearing(home: Pt, enemy: Pt, p: Pt) -> u8 {
    let (ax, ay) = (enemy.x - home.x, enemy.y - home.y);
    let span = (ax * ax + ay * ay).sqrt().max(1.0);
    let (px, py) = (p.x - home.x, p.y - home.y);
    let across = (ax * py - ay * px) / span;
    if across.abs() <= MIDDLE * span {
        0
    } else if across > 0.0 {
        1
    } else {
        2
    }
}

/// How far out along `path` (home and the towers) `p` lies, and how far off it: past the
/// last stop, measured straight from it.
fn outward(path: &[Pt], p: Pt) -> (f64, f64) {
    let lane = Lane {
        path: path.to_vec(),
        ours: None,
        theirs: None,
    };
    let (along, off) = lane.project(p);
    let end = lane.length();
    match path.last() {
        Some(&last) if along >= end - 1e-6 && path.len() >= 2 => (end + dist(last, p), 0.0),
        Some(&last) if path.len() < 2 => (dist(last, p), 0.0),
        _ => (along, off),
    }
}

/// A share of health, 0 to 1.
pub fn share(f: &Frame, k: &Known) -> f64 {
    f64::from(k.hp.unwrap_or(0)) / f64::from(f.max_hp(k).max(1))
}

/// Whether `k` is a power-up: an item taken on pickup.
fn power_up(f: &Frame, k: &Known) -> bool {
    matches!(
        f.catalog().items.get(k.def).map(|d| &d.effect),
        Some(ItemEffect::Consumable {
            on_pickup: Some(true),
            ..
        })
    )
}

/// Dota's respawn time by level, seconds: how long an enemy hero seen falling stays down.
fn respawn(level: u32) -> u32 {
    const TIMES: [u32; 25] = [
        12, 15, 18, 21, 24, 26, 28, 30, 32, 34, 36, 44, 46, 48, 50, 52, 54, 65, 70, 75, 80, 85, 90,
        95, 100,
    ];
    TIMES[(level.max(1) as usize - 1).min(TIMES.len() - 1)]
}

/// A shooting structure's reach from its centre, strength and damage per second: its own
/// weapon or its crew's (a tower's gunner), past its footprint.
fn shooter(f: &Frame, k: &Known) -> Option<(f64, f64, f64)> {
    let d = f.def(k);
    let gun = if d.behaviors.combat.is_some() {
        d
    } else {
        let crew = d.garrison.as_ref()?.crew.as_ref()?;
        f.definition(f.find(crew.as_str())?)
    };
    let combat = gun.behaviors.combat.as_ref()?;
    let half = d
        .footprint
        .as_ref()
        .map_or(0.0, |fp| f64::from(fp.width.max(fp.depth)) / 2.0);
    let hp = f64::from(k.hp.unwrap_or(0));
    let power = f.nominal_power(gun, Some(hp), None, None, None);
    let cycle = f64::from(crate::combat::ticks(combat.cooldown_ticks).max(1));
    let dps = f64::from(combat.damage) * f64::from(crate::mission::TICKS_PER_SECOND) / cycle;
    Some((combat.range + half + 1.0, power, dps))
}

/// A hero's fighting strength with its spells: its weapon and health, a quarter more for
/// each spell it has ready (at most three). An own hero's are counted (learned, cooled
/// down, paid for); another's are private, so it is taken to have one ready for every two
/// levels (no more than it has).
pub fn might(f: &Frame, k: &Known) -> f64 {
    let ready = match f
        .own_entity(k)
        .and_then(|e| e.caster.as_deref().map(|c| (e, c)))
    {
        Some((e, c)) => {
            let spells = f.input.spells;
            f.catalog().spells.caster(e.definition).map_or(0, |policy| {
                policy
                    .bindings
                    .iter()
                    .enumerate()
                    .filter(|(i, d)| {
                        let rank = c.ranks.get(*i).copied().unwrap_or(0);
                        let a = spells.ability(d.ability);
                        rank > 0
                            && !crate::abilities::library::passive(a)
                            && c.cooldowns.get(&d.ability).is_none_or(|&t| t <= f.tick)
                            && c.mana
                                >= crate::abilities::library::value(a, rank, &a.cast.cost.amount)
                                    .max(0) as u32
                    })
                    .count()
            })
        }
        None => {
            let spells = f.catalog().spells.caster(k.def).map_or(0, |policy| {
                policy
                    .bindings
                    .iter()
                    .filter(|d| {
                        !crate::abilities::library::passive(f.input.spells.ability(d.ability))
                    })
                    .count()
            });
            f.stats(k)
                .map_or(1, |s| s.level.div_ceil(2) as usize)
                .min(spells)
        }
    };
    f.power(k) * (1.0 + 0.25 * ready.min(3) as f64)
}
