//! Hero bots (D198, D223): a computer player with neither workers nor buildings (a hero
//! map's seat: a selector, or only its hero) plays its heroes the way a Dota 2 bot does.
//!
//! The decision logic is after OpenHyperAI by Mingyou Xia (MIT; THIRD-PARTY-NOTICES.md),
//! rebuilt for this engine rather than translated: every decision each hero scores every
//! mode's desire (0 to 1000 for Dota's 0 to 1; more beats everything), the most wanted mode
//! runs its think, as Valve's bot framework does. One file per mode, as OpenHyperAI has:
//!
//! - [`laning`]: wanted most early; last hits (counting the blows already on their way),
//!   denies, standing behind where the waves meet by the longest attack range near.
//! - [`retreat`]: health and mana with five seconds' regeneration, enemies against allies,
//!   creeps and towers hitting it, OpenHyperAI's "should run" cases (diving a tower early,
//!   chasing too deep, caught alone); to the fountain until healed.
//! - [`attack`]: an enemy hero its side can kill (damage over three seconds against health,
//!   the strengths near), harass in lane, an ally's fight within reach, a team fight; the
//!   target scored by reach, health and allied damage on it.
//! - [`team_roam`]: the last hit worth more than anything, helping an ally an enemy hero is
//!   hitting, hitting a tower the creeps tank.
//! - [`roam`]: OpenHyperAI's lane gank (shipped switched off there): mid and a support walk
//!   to a lane whose enemy presses an allied tower with an ally there.
//! - [`farm`]: after the laning phase, a wave near, the nearest free lane front, or a camp
//!   nobody of the team is nearer.
//! - [`push`]: per lane with the team's choice of lane (allies' distance, enemies there, the
//!   furthest pushed), creeps before structures, out of a tower's fire.
//! - [`defend`]: the furthest allied structure of a lane under threat; who goes by position
//!   and threat, everyone for the base.
//! - [`rune`]: a power-up, the nearest teammate going.
//! - [`ward`]: the support plants sight ahead of the outermost towers.
//! - [`items`]: shopping, the courier, selling for upgrades, consumables (a teleport kept
//!   at hand), hiring.
//! - [`teleport`]: after a mode is chosen, a teleport toward its goal when that is far.
//!
//! Positions ([`roles`]) come from the seat's place among its side's hero seats: mid 2,
//! safe lane 1, offlane 3, then supports 5 and 4, repeating for larger sides; a three-hero
//! side's offlaner also takes the supports' duties. Group sizes scale with the side
//! (OpenHyperAI's three of five is three-fifths, never fewer than three). What each hero
//! knows is its team's sight ([`picture`]), never more; every number is plain arithmetic
//! in a fixed order (D4), nothing random.
//!
//! Where three a side or this engine differ from Dota, the port adapts and says so where it
//! does: one hero to a lane (a lone push only where no enemy hero is near), far defenders
//! discounted without a ready teleport, a retreat fading over seconds instead of flipping, no
//! enemy net worth (the late game itself stands in for a lead), fights taken only when the
//! side kills clearly faster than it dies, no dive under an untanked tower.
//!
//! Distances: within a fight Dota's 70 units are one cell (attack ranges match); map-scale
//! ones ("far from the fountain") are scaled by home to enemy home against Dota's 19,000
//! units, since our heroes cross it in about the same time.

mod attack;
mod defend;
mod farm;
mod items;
mod laning;
mod picture;
mod push;
mod retreat;
mod roam;
mod roles;
mod rune;
mod team_roam;
mod teleport;
mod ward;

use super::{
    Beat,
    frame::{Frame, Known},
    geography::{Pt, dist},
};
use crate::{action::Action, orders::Order};
use picture::{Hero, Picture};
use serde::{Deserialize, Serialize};

pub use picture::might;

/// What a hero is doing: the mode that won its last decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Laning,
    Retreat,
    Attack,
    TeamRoam,
    Roam,
    Farm,
    Push,
    Defend,
    Rune,
    Ward,
    Shop,
}

/// A hero seen lately, with what hit it (own team's heroes) and when it fell.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watch {
    pub id: u32,
    pub hp: u32,
    /// Damage taken lately, decaying.
    pub hurt: u32,
    pub seen: u32,
    pub hostile: bool,
    pub level: u32,
    /// Where it was last seen (cells).
    pub x: f64,
    pub y: f64,
    /// Last ticks it lost health to a hero, a creep or camp creature, a tower.
    #[serde(default)]
    pub by_hero: u32,
    #[serde(default)]
    pub by_creep: u32,
    #[serde(default)]
    pub by_tower: u32,
    /// The tick it was seen falling.
    #[serde(default)]
    pub died: u32,
}

/// What an own hero is doing and what its modes hold between decisions.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub hero: u32,
    pub mode: Mode,
    /// The desire it won with.
    pub desire: i32,
    /// The unit it engages, the structure it pushes or defends; 0 for none.
    pub target: u32,
    pub since: u32,
    /// The attack desire, smoothed (OpenHyperAI keeps 70% of the last one).
    #[serde(default)]
    pub attack: i32,
    /// "Should run" (retreat): until this tick it runs whatever else is wanted.
    #[serde(default)]
    pub run_until: u32,
    /// A gank (roam): the lane plus one, since when, when it arrived, no new one before.
    #[serde(default)]
    pub gank_lane: u8,
    #[serde(default)]
    pub gank_since: u32,
    #[serde(default)]
    pub gank_arrived: u32,
    #[serde(default)]
    pub gank_after: u32,
    /// The structure push keeps hitting, and until when it does not reconsider.
    #[serde(default)]
    pub push_target: u32,
    #[serde(default)]
    pub push_lock: u32,
}

/// A camp site found empty, until when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleared {
    pub camp: String,
    pub until: u32,
}

/// A ward the player planted: where, and until when its sight lasts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Planted {
    pub x: f64,
    pub y: f64,
    pub until: u32,
}

/// A place a power-up was seen: where, when last seen there, and when it was gone.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub seen: u32,
    #[serde(default)]
    pub gone: u32,
}

/// A structure seen: whose side, its lane, whether it is barracks (shoots nothing, not the
/// ancient).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Structure {
    pub id: u32,
    pub ours: bool,
    pub lane: u8,
    pub barracks: bool,
}

/// How the match goes as the player saw it: enemy heroes seen falling and own side's,
/// enemy structures seen destroyed and own side's, and the fallen structures.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    pub kills: u32,
    pub losses: u32,
    pub taken: u32,
    pub lost: u32,
    /// Structures standing as last seen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub standing: Vec<Structure>,
    /// Structures seen destroyed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fallen: Vec<Structure>,
}

/// What hero play remembers (saved with the AI's memory).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeroPlay {
    /// Where the player started, in cells.
    pub home: Option<(f64, f64)>,
    /// Heroes seen, by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub watch: Vec<Watch>,
    /// What each own hero is doing, by hero id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plans: Vec<Plan>,
    /// Camp sites found empty, by camp id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cleared: Vec<Cleared>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wards: Vec<Planted>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spots: Vec<Spot>,
    #[serde(default)]
    pub score: Score,
}

/// Whether `f`'s player plays its heroes: it has neither workers nor buildings.
pub fn hero_only(f: &Frame) -> bool {
    f.workers.is_empty() && f.buildings.is_empty() && !f.own.is_empty()
}

/// Ticks in `seconds`.
pub(crate) const fn ticks(seconds: u32) -> u32 {
    seconds * crate::mission::TICKS_PER_SECOND
}

/// Dota units within a fight, in cells.
pub(crate) fn near(units: f64) -> f64 {
    units / 70.0
}

/// Dota units across the map, in cells: scaled by our span against Dota's.
pub(crate) fn far(p: &Picture, units: f64) -> f64 {
    units * p.span / 19000.0
}

/// Valve's `RemapValClamped`: `v` from `a..b` onto `c..d`, clamped (a > b inverts).
pub(crate) fn remap(v: f64, a: f64, b: f64, c: f64, d: f64) -> f64 {
    if (b - a).abs() < 1e-9 {
        return if v >= b { d } else { c };
    }
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    c + (d - c) * t
}

/// A desire of Dota's 0-to-1 scale, in thousandths.
pub(crate) fn permille(x: f64) -> i32 {
    (x * 1000.0).round() as i32
}

/// Seconds of match time.
pub(crate) fn seconds(tick: u32) -> f64 {
    f64::from(tick) / f64::from(crate::mission::TICKS_PER_SECOND)
}

/// OpenHyperAI's phases, for a three-a-side match about two thirds of Dota's length: the
/// early game before 10 minutes, the late game after 18.
pub(crate) fn early(tick: u32) -> bool {
    tick < ticks(10 * 60)
}

pub(crate) fn late(tick: u32) -> bool {
    tick > ticks(18 * 60)
}

/// One own hero as its modes see it.
pub struct Bot<'f, 'a> {
    pub k: &'f Known<'a>,
    pub me: Hero<'f, 'a>,
    /// Shares of health and mana (mana 1 without a pool).
    pub hp: f64,
    pub mp: f64,
    pub health: f64,
    pub max_hp: f64,
    pub mana: u32,
    /// Regeneration per second.
    pub regen: f64,
    pub mana_regen: f64,
    pub max_mana: f64,
    pub level: u32,
    /// Its weapon: reach between bodies, cells; damage of one blow on an average lane
    /// creep; ticks per swing and before the blow lands; missile speed (cells per second,
    /// 0 for melee); its own radius.
    pub reach: f64,
    pub cycle: f64,
    pub windup: f64,
    pub missile: f64,
    pub radius: f64,
    /// Cells per second.
    pub speed: f64,
    /// The lane it was given (0 middle, 1 left, 2 right), its position (1 to 5), and
    /// whether it does a support's work ([`roles`]).
    pub lane: u8,
    pub pos: u8,
    pub support: bool,
    pub plan: Plan,
    pub watch: Watch,
    /// The player's net worth: goods held and items carried, by price.
    pub worth: u32,
}

impl Bot<'_, '_> {
    /// Damage one of its blows does to `target`.
    pub fn blow(&self, f: &Frame, target: &Known) -> f64 {
        f.damage(target, self.k)
    }

    /// Damage per second against `target`.
    pub fn dps(&self, f: &Frame, target: &Known) -> f64 {
        self.blow(f, target) * f64::from(crate::mission::TICKS_PER_SECOND) / self.cycle.max(1.0)
    }

    /// Ticks until a blow ordered now lands on `target`: walking into reach, the wind-up,
    /// the missile's flight.
    pub fn delay(&self, f: &Frame, target: &Known) -> f64 {
        let gap = edge(f, self.k, target);
        let walk = (gap - self.reach).max(0.0) / self.speed.max(0.5);
        let flight = if self.missile > 0.0 {
            gap.min(self.reach) / self.missile
        } else {
            0.0
        };
        let tps = f64::from(crate::mission::TICKS_PER_SECOND);
        (walk + flight) * tps + self.windup
    }

    /// Whether it lost health to a hero, a creep or a tower within `secs` seconds.
    pub fn hit_by_hero(&self, tick: u32, secs: u32) -> bool {
        self.watch.by_hero > 0 && self.watch.by_hero + ticks(secs) >= tick
    }

    pub fn hit_by_creep(&self, tick: u32, secs: u32) -> bool {
        self.watch.by_creep > 0 && self.watch.by_creep + ticks(secs) >= tick
    }

    pub fn hit_by_tower(&self, tick: u32, secs: u32) -> bool {
        self.watch.by_tower > 0 && self.watch.by_tower + ticks(secs) >= tick
    }

    /// OpenHyperAI's `IsRetreating`: its last decision was a retreat wanted above half.
    pub fn retreating(&self) -> bool {
        self.plan.mode == Mode::Retreat && self.plan.desire > 500
    }

    /// OpenHyperAI's `IsGoingOnSomeone`: it attacks, roams or helps an ally.
    pub fn going_on_someone(&self) -> bool {
        matches!(self.plan.mode, Mode::Attack | Mode::Roam | Mode::TeamRoam)
            && self.plan.target != 0
    }

    pub fn core(&self) -> bool {
        self.pos <= 3
    }

    /// Distance from home (the fountain).
    pub fn from_home(&self, p: &Picture) -> f64 {
        dist(self.k.p, p.home)
    }
}

/// OpenHyperAI's laning phase: the first ten minutes, or fourteen while poor.
pub(crate) fn laning_phase(tick: u32, worth: u32) -> bool {
    tick < ticks(10 * 60) || tick < ticks(14 * 60) && worth < 8000
}

/// The gap between two bodies' edges (cells).
pub(crate) fn edge(f: &Frame, a: &Known, b: &Known) -> f64 {
    (dist(a.p, b.p) - radius(f, a) - radius(f, b)).max(0.0)
}

/// A body's radius: a unit's, or half a structure's footprint.
pub(crate) fn radius(f: &Frame, k: &Known) -> f64 {
    let d = f.def(k);
    if let Some(r) = d.dimensions.as_ref().map(|x| x.radius).filter(|&r| r > 0.0) {
        return r;
    }
    d.footprint
        .as_ref()
        .map_or(0.4, |fp| f64::from(fp.width.min(fp.depth)) / 2.0)
}

/// What a mode wants: its desire and, for its think, a target.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Want {
    pub mode: Mode,
    pub desire: i32,
    /// A unit or structure, a lane, a camp: the mode's own reading.
    pub target: u32,
    pub at: Option<Pt>,
}

impl Want {
    pub fn new(mode: Mode, desire: i32) -> Self {
        Self {
            mode,
            desire,
            target: 0,
            at: None,
        }
    }

    pub fn on(mut self, target: u32) -> Self {
        self.target = target;
        self
    }

    pub fn at(mut self, at: Pt) -> Self {
        self.at = Some(at);
        self
    }
}

/// Everything a mode reads.
pub(crate) struct Ctx<'c, 'f, 'a> {
    pub f: &'f Frame<'a>,
    pub p: &'c Picture<'f, 'a>,
    pub s: &'c HeroPlay,
}

/// One decision of hero play.
pub fn play(b: &mut Beat) {
    let f = b.f;
    let home = match b.s.heroes.home {
        Some((x, y)) => Pt::new(x, y),
        None => {
            // The start nearest its first units.
            let first = f.own.first().map(|&i| f.at(i).p).unwrap_or_default();
            let start = f
                .geo
                .starts
                .iter()
                .copied()
                .min_by(|a, b| dist(*a, first).total_cmp(&dist(*b, first)))
                .unwrap_or(first);
            b.s.heroes.home = Some((start.x, start.y));
            start
        }
    };
    let heroes: Vec<&Known> = f
        .own
        .iter()
        .map(|&i| f.at(i))
        .filter(|k| k.unit && k.alive() && f.def(k).is_hero() && !k.image())
        .collect();
    if heroes.is_empty() && f.fallen.is_empty() {
        items::hire(b);
        return;
    }
    let memory = b.s.heroes.clone();
    let picture = Picture::new(f, &memory, home);
    watch(b, &picture);
    rune::remember(b, &picture);
    items::courier(b);
    b.s.heroes
        .plans
        .retain(|p| heroes.iter().any(|h| h.id == p.hero));
    b.s.heroes.cleared.retain(|c| c.until > f.tick);
    b.s.heroes.wards.retain(|w| w.until > f.tick);
    let memory = b.s.heroes.clone();
    let c = Ctx {
        f,
        p: &picture,
        s: &memory,
    };
    for hero in heroes {
        if f.casting(hero) {
            teleport::guard(b, &picture, &memory, hero);
            continue;
        }
        if f.stunned(hero) {
            continue;
        }
        let Some(bot) = bot(&c, hero) else {
            continue;
        };
        decide(b, &c, &bot);
    }
}

/// The context of own hero `k`.
fn bot<'f, 'a>(c: &Ctx<'_, 'f, 'a>, k: &'f Known<'a>) -> Option<Bot<'f, 'a>> {
    let f = c.f;
    let me = *c.p.allies.iter().find(|h| h.k.id == k.id)?;
    let stats = f.stats(k)?;
    let e = f.own_entity(k)?;
    let mana = e.caster.as_deref().map_or(0, |x| x.mana);
    let weapon = f.input.senses().combat.weapon(k.def).copied();
    let cycle = f64::from(stats.cooldown_ticks.max(1));
    let windup = weapon.map_or(0.0, |w| f64::from(w.timing(stats.cooldown_ticks).0));
    let missile = match weapon.map(|w| w.delivery) {
        Some(crate::combat::rules::Delivery::Missile { speed }) => f64::from(speed),
        _ => 0.0,
    };
    let base = f
        .def(k)
        .behaviors
        .movement
        .as_ref()
        .map_or(5.0, |m| m.speed);
    let plan =
        c.s.plans
            .iter()
            .find(|x| x.hero == k.id)
            .copied()
            .unwrap_or(Plan {
                hero: k.id,
                since: f.tick,
                ..Default::default()
            });
    let watch =
        c.s.watch
            .iter()
            .find(|w| w.id == k.id)
            .copied()
            .unwrap_or(Watch {
                id: k.id,
                hp: k.hp.unwrap_or(0),
                hurt: 0,
                seen: f.tick,
                hostile: false,
                level: stats.level,
                x: k.p.x,
                y: k.p.y,
                by_hero: 0,
                by_creep: 0,
                by_tower: 0,
                died: 0,
            });
    let role = roles::of(f, f.me);
    let lane = role.lane;
    Some(Bot {
        k,
        me,
        hp: me.hp,
        mp: if stats.max_mana == 0 {
            1.0
        } else {
            f64::from(mana) / f64::from(stats.max_mana)
        },
        health: f64::from(k.hp.unwrap_or(0)),
        max_hp: f64::from(stats.max_hp.max(1)),
        mana,
        regen: stats.health_regen,
        mana_regen: stats.mana_regen,
        max_mana: f64::from(stats.max_mana),
        level: stats.level,
        reach: weapon.map_or(me.reach, |w| w.range),
        cycle,
        windup,
        missile,
        radius: radius(f, k),
        speed: base * f64::from(stats.move_speed_permille.max(1)) / 1000.0,
        lane,
        pos: role.pos,
        support: role.support,
        plan,
        watch,
        worth: items::worth(f, k),
    })
}

/// Brings the watch over every hero in sight up to date: health, damage taken since the
/// last decision (decaying), and for allied heroes what dealt it: an enemy hero engaging
/// it, a creep or camp creature, a tower; heroes seen falling.
fn watch(b: &mut Beat, p: &Picture) {
    let f = b.f;
    let tick = f.tick;
    let gap = f.rules.decision_ticks * 3;
    tally(f, p, &mut b.s.heroes.score);
    let (mut kills, mut losses) = (0, 0);
    let watch = &mut b.s.heroes.watch;
    for h in p.allies.iter().chain(&p.foes) {
        let k = h.k;
        let hp = k.hp.unwrap_or(0);
        let i = match watch.binary_search_by_key(&k.id, |w| w.id) {
            Ok(i) => i,
            Err(i) => {
                watch.insert(
                    i,
                    Watch {
                        id: k.id,
                        hp,
                        hurt: 0,
                        seen: tick,
                        hostile: k.hostile == Some(true),
                        level: h.level,
                        x: k.p.x,
                        y: k.p.y,
                        by_hero: 0,
                        by_creep: 0,
                        by_tower: 0,
                        died: 0,
                    },
                );
                i
            }
        };
        let w = &mut watch[i];
        let lost = if w.seen + gap >= tick {
            w.hp.saturating_sub(hp)
        } else {
            0
        };
        w.hurt = w.hurt * 7 / 8 + lost;
        if lost > 0 && k.hostile != Some(true) {
            let heroes = p.foes_on(k.id).count() > 0
                || p.foes.iter().any(|e| {
                    e.target.is_none() && dist(e.k.p, k.p) <= e.reach + 4.0 && e.reach > 0.0
                });
            let creeps = p
                .foe_creeps
                .iter()
                .chain(&p.neutrals)
                .any(|c| c.target == Some(k.id));
            let tower = p.foe_towers.iter().any(|t| {
                t.target == Some(k.id) || t.target.is_none() && dist(t.k.p, k.p) <= t.reach
            });
            if heroes {
                w.by_hero = tick;
            }
            if creeps {
                w.by_creep = tick;
            }
            if tower {
                w.by_tower = tick;
            }
            if !heroes && !creeps && !tower {
                // Hurt with nothing seen engaging it: a spell from a hero, as Dota counts.
                w.by_hero = tick;
            }
        }
        w.hp = hp;
        w.seen = tick;
        w.level = h.level;
        w.x = k.p.x;
        w.y = k.p.y;
    }
    for d in f
        .deaths
        .iter()
        .filter(|d| f.definition(d.definition).is_hero())
    {
        if let Ok(i) = watch.binary_search_by_key(&d.id.0, |w| w.id)
            && watch[i].died < d.tick
            && watch[i].seen <= d.tick + gap
            && d.tick + ticks(10) >= tick
        {
            watch[i].died = d.tick;
            if watch[i].hostile {
                kills += 1;
            } else {
                losses += 1;
            }
        }
    }
    // Enemy heroes are kept (they are counted); allies seen lately only.
    watch.retain(|w| w.hostile || w.seen + ticks(60) > tick);
    b.s.heroes.score.kills += kills;
    b.s.heroes.score.losses += losses;
}

/// Brings the score's structures up to date: each seen is registered; one registered and
/// no longer known (seen destroyed) counts as taken or lost.
fn tally(f: &Frame, p: &Picture, score: &mut Score) {
    let ancients = [
        p.ancient(f, true).map(|k| k.id),
        p.ancient(f, false).map(|k| k.id),
    ];
    let shoots = |id: u32| {
        p.ally_towers
            .iter()
            .chain(&p.foe_towers)
            .any(|t| t.k.id == id)
    };
    for (ours, list) in [(true, &p.ally_structures), (false, &p.foe_structures)] {
        for k in list.iter() {
            if score.standing.iter().any(|s| s.id == k.id) {
                continue;
            }
            score.standing.push(Structure {
                id: k.id,
                ours,
                lane: picture::bearing(p.home, p.enemy, k.p),
                barracks: !shoots(k.id) && !ancients.contains(&Some(k.id)),
            });
        }
    }
    let mut gone = Vec::new();
    score.standing.retain(|s| {
        let known = f.get(s.id).is_some_and(|k| k.alive());
        if !known {
            gone.push(*s);
        }
        known
    });
    for s in gone {
        if s.ours {
            score.lost += 1;
        } else {
            score.taken += 1;
        }
        score.fallen.push(s);
    }
    score.standing.sort_by_key(|s| s.id);
}

/// Scores every mode for `bot` and runs the most wanted one's think.
fn decide(b: &mut Beat, c: &Ctx, bot: &Bot) {
    let tick = c.f.tick;
    let mut wants: Vec<Want> = Vec::with_capacity(12);
    wants.extend(laning::desire(c, bot));
    wants.extend(retreat::desire(c, bot));
    let attack = attack::desire(c, bot);
    // OpenHyperAI smooths the attack desire every frame (70% of the last, 30% of the new);
    // at four decisions a second that is about 40% and 60%.
    let raw = attack.map_or(0, |w| w.desire);
    let smoothed = (bot.plan.attack * 4 + raw * 6) / 10;
    if let Some(mut w) = attack {
        w.desire = smoothed;
        wants.push(w);
    }
    wants.extend(team_roam::desire(c, bot));
    wants.extend(roam::desire(c, bot));
    wants.extend(farm::desire(c, bot));
    wants.extend(push::desire(c, bot));
    wants.extend(defend::desire(c, bot));
    wants.extend(rune::desire(c, bot));
    wants.extend(ward::desire(c, bot));
    wants.extend(items::desire(c, bot));
    // The most wanted; on a tie the mode it is in, then the earlier listed.
    let mut best: Option<Want> = None;
    for w in &wants {
        let better = match best {
            None => true,
            Some(x) => {
                w.desire > x.desire
                    || w.desire == x.desire && w.mode == bot.plan.mode && x.mode != bot.plan.mode
            }
        };
        if better {
            best = Some(*w);
        }
    }
    let choice = best.unwrap_or(Want::new(Mode::Laning, 0));
    let attack_desire = smoothed.max(0);
    update_plan(b, bot.k.id, |x| {
        if x.mode != choice.mode || x.target != choice.target {
            x.since = tick;
        }
        // A gank over rests the next one.
        if x.mode == Mode::Roam && choice.mode != Mode::Roam && x.gank_lane != 0 {
            x.gank_lane = 0;
            x.gank_after = tick + ticks(180);
        }
        x.mode = choice.mode;
        x.desire = choice.desire;
        x.target = choice.target;
        x.attack = attack_desire;
    });
    // Buying where it stands costs no step; selling at a shop takes this one.
    items::buy_here(b, c, bot);
    // A far goal: teleport toward it when a teleport is ready.
    if teleport::consider(b, c, bot, choice) {
        return;
    }
    match choice.mode {
        Mode::Laning => laning::think(b, c, bot),
        Mode::Retreat => retreat::think(b, c, bot, choice),
        Mode::Attack => attack::think(b, c, bot, choice),
        Mode::TeamRoam => team_roam::think(b, c, bot, choice),
        Mode::Roam => roam::think(b, c, bot, choice),
        Mode::Farm => farm::think(b, c, bot, choice),
        Mode::Push => push::think(b, c, bot, choice),
        Mode::Defend => defend::think(b, c, bot, choice),
        Mode::Rune => rune::think(b, c, bot, choice),
        Mode::Ward => ward::think(b, c, bot, choice),
        Mode::Shop => items::think(b, c, bot, choice),
    }
}

/// Changes (or starts) the plan of `hero`.
pub(crate) fn update_plan(b: &mut Beat, hero: u32, change: impl FnOnce(&mut Plan)) {
    let tick = b.f.tick;
    let plans = &mut b.s.heroes.plans;
    let i = match plans.binary_search_by_key(&hero, |p| p.hero) {
        Ok(i) => i,
        Err(i) => {
            plans.insert(
                i,
                Plan {
                    hero,
                    since: tick,
                    ..Default::default()
                },
            );
            i
        }
    };
    change(&mut plans[i]);
}

/// An order is given again once its goal is this far from where it should be (cells).
const DRIFT: f64 = 2.0;

/// Orders `hero` to `to` unless it is already headed there.
pub(crate) fn go(b: &mut Beat, hero: &Known, to: Pt, attack_move: bool, why: &str) {
    let f = b.f;
    let to = Pt::new(
        to.x.clamp(1.0, f64::from(f.geo.size) - 2.0),
        to.y.clamp(1.0, f64::from(f.geo.size) - 2.0),
    );
    let headed = match f.order(hero) {
        Some(Order::Move {
            destination,
            attack_move: a,
        }) => {
            let d = Pt::new(f64::from(destination.x), f64::from(destination.y));
            dist(d, to) <= DRIFT && *a == attack_move
        }
        _ => false,
    };
    if headed || dist(hero.p, to) <= 1.0 {
        return;
    }
    b.emit(
        Action::Move {
            actors: vec![hero.id],
            destination: f.geo.cell_point(to),
            attack_move: Some(attack_move),
            append: None,
        },
        why,
    );
}

/// Walks `hero` to `to`, and once there holds: it fights only what comes within its reach
/// and is never drawn into the wave.
pub(crate) fn stand(b: &mut Beat, hero: &Known, to: Pt, why: &str) {
    if dist(hero.p, to) > 1.5 {
        go(b, hero, to, false, why);
        return;
    }
    if matches!(b.f.order(hero), Some(Order::Hold)) {
        return;
    }
    b.emit(
        Action::Hold {
            actors: vec![hero.id],
            append: None,
        },
        why,
    );
}

/// Orders `hero` to attack `target` unless it already is.
pub(crate) fn attack(b: &mut Beat, hero: &Known, target: u32, force: bool, why: &str) {
    if matches!(b.f.order(hero), Some(Order::Attack { target: t, .. }) if t.0 == target) {
        return;
    }
    b.emit(
        Action::Attack {
            actors: vec![hero.id],
            target,
            force: force.then_some(true),
            append: None,
        },
        why,
    );
}

/// A unit vector from `a` toward `b` (none when they meet).
pub(crate) fn toward(a: Pt, b: Pt) -> (f64, f64) {
    let d = dist(a, b);
    if d < 0.01 {
        (0.0, 0.0)
    } else {
        ((b.x - a.x) / d, (b.y - a.y) / d)
    }
}

/// `p` moved `d` cells toward `to` (OpenHyperAI's location offset toward the fountain).
pub(crate) fn offset(p: Pt, to: Pt, d: f64) -> Pt {
    let (ux, uy) = toward(p, to);
    Pt::new(p.x + ux * d, p.y + uy * d)
}

/// Damage per second `attacker`'s weapon does to `target`.
pub(crate) fn dps_of(f: &Frame, attacker: &Known, target: &Known) -> f64 {
    let cycle = f
        .stats(attacker)
        .map(|s| f64::from(s.cooldown_ticks.max(1)))
        .or_else(|| {
            f.def(attacker)
                .behaviors
                .combat
                .as_ref()
                .map(|c| f64::from(crate::combat::ticks(c.cooldown_ticks).max(1)))
        })
        .unwrap_or(40.0);
    f.damage(target, attacker) * f64::from(crate::mission::TICKS_PER_SECOND) / cycle
}

/// OpenHyperAI's `WillKillTarget`: a blow of `damage` ordered now kills `target`, counting
/// the blows sure to land on it first (swings begun, missiles in flight the player saw
/// loosed) and half of what the other units engaging it deal meanwhile on average.
pub(crate) fn will_kill(c: &Ctx, target: &Known, damage: f64, delay: f64, by: u32) -> bool {
    let f = c.f;
    let hp = f64::from(target.hp.unwrap_or(0));
    if hp <= 0.0 {
        return false;
    }
    let tick = f64::from(f.tick);
    let lands = tick + delay;
    let tps = f64::from(crate::mission::TICKS_PER_SECOND);
    let secs = delay / tps;
    let combat = f.input.senses().combat;
    let armor = combat.profile(target.def).armor;
    let value = f.stats(target).map_or_else(
        || f.def(target).body.as_ref().map_or(0, |b| b.armor as i32),
        |s| s.armor,
    );
    // Missiles on their way.
    let mut certain: f64 = f
        .input
        .state
        .combat
        .missiles
        .iter()
        .filter(|m| !m.resolved && m.target.0 == target.id)
        .filter(|m| f64::from(m.impact) <= lands && m.viewers.contains(&f.me))
        .map(|m| {
            armor.map_or(m.damage_milli as f64 / 1000.0, |a| {
                f64::from(combat.mitigate(
                    m.damage_milli,
                    crate::combat::rules::DamageType(m.damage_type),
                    a,
                    value,
                ))
            })
        })
        .sum();
    let mut average = 0.0;
    let units =
        c.p.ally_creeps
            .iter()
            .chain(&c.p.foe_creeps)
            .chain(&c.p.neutrals)
            .map(|u| (u.k, u.target, u.reach))
            .chain(
                c.p.allies
                    .iter()
                    .chain(&c.p.foes)
                    .map(|h| (h.k, h.target, h.reach)),
            );
    for (k, engaged, reach) in units {
        if engaged != Some(target.id) || k.id == by || edge(f, k, target) > reach + 1.0 {
            continue;
        }
        let blow = f.damage(target, k);
        let ranged = reach > 1.5;
        match k.swing() {
            // A melee swing begun lands at its impact; a shot leaves then and flies.
            Some((t, impact)) if t == target.id && !ranged && f64::from(impact) <= lands => {
                certain += blow;
            }
            _ => average += dps_of(f, k, target) * secs,
        }
    }
    let towers: f64 =
        c.p.ally_towers
            .iter()
            .chain(&c.p.foe_towers)
            .filter(|t| t.target == Some(target.id))
            .map(|t| t.dps * secs)
            .sum();
    damage + certain + (average + towers) * 0.5 >= hp
}

/// The creep of `wave` to hit: one a blow kills now (the nearest), else the one it is
/// hitting, else the weakest in reach (OpenHyperAI's `GetAttackableWeakestUnit`), else the
/// nearest.
pub(crate) fn weakest<'f, 'a>(
    c: &Ctx<'_, 'f, 'a>,
    bot: &Bot,
    wave: &[&picture::Body<'f, 'a>],
) -> Option<&'f Known<'a>> {
    let f = c.f;
    let here = bot.k.p;
    let nearest = |a: &&&picture::Body, b: &&&picture::Body| {
        dist(a.k.p, here)
            .total_cmp(&dist(b.k.p, here))
            .then(a.k.id.cmp(&b.k.id))
    };
    if let Some(x) = wave
        .iter()
        .filter(|x| will_kill(c, x.k, bot.blow(f, x.k), bot.delay(f, x.k), bot.k.id))
        .min_by(nearest)
    {
        return Some(x.k);
    }
    if let Some(Order::Attack { target, .. }) = f.order(bot.k)
        && let Some(x) = wave.iter().find(|x| x.k.id == target.0)
    {
        return Some(x.k);
    }
    wave.iter()
        .filter(|x| edge(f, bot.k, x.k) <= bot.reach + 1.0)
        .min_by(|a, b| a.k.hp.cmp(&b.k.hp).then(a.k.id.cmp(&b.k.id)))
        .or_else(|| wave.iter().min_by(nearest))
        .map(|x| x.k)
}
