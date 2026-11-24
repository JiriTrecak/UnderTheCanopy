//! The colony planner (old `ai/economy.ts`): rebuilding, supply, hero revival and
//! recruitment, army production, upgrades, research, outposts, timber, worker training
//! and harvesting assignments. Every quantity comes from the player's own stocks and the
//! content's recipes; nothing names a content id.

use super::{
    AiRules, Beat,
    frame::{Frame, Known},
    geography::{Compass, Pt, dist},
    placement::{placeable, snap},
    rules::AiWorkers,
    state::site_key,
};
use crate::{
    action::{Action, FoundationPoint, HalfCells},
    catalog::{Catalog, Def},
    economy::{production::lane_size, revival, supply},
    heroes::Roster,
    orders::Order,
    terrain::footprint::{BUILDING_CELL, Extent, resource_center_separation},
};
use canopy_content::{
    Id,
    game::{Cost, Creation, Definition, Kind, ProductionMode},
    placement::Owner,
};
use std::collections::BTreeMap;

type Bill = Vec<(Id, u32)>;

fn add_max(bill: &mut Bill, item: &Id, amount: u32) {
    match bill.iter_mut().find(|(i, _)| i == item) {
        Some((_, n)) => *n = (*n).max(amount),
        None => bill.push((item.clone(), amount)),
    }
}

fn items(d: &Definition) -> &[Cost] {
    d.creation.as_ref().map_or(&[], |c| c.items())
}

/// The economy pass with its revival savings guard.
struct Planner<'b, 'f, 'a> {
    b: &'b mut Beat<'f, 'a>,
    /// Goods kept for reviving a hero; spending below them is refused unless the
    /// workforce must recover.
    savings: Bill,
}

impl<'b, 'f, 'a> Planner<'b, 'f, 'a> {
    fn emit(&mut self, action: Action, reason: impl Into<String>) -> bool {
        let f = self.b.f;
        if !self.savings.is_empty() {
            let catalog = f.catalog();
            let recruit = match &action {
                Action::Produce { definition, .. } => f.find(definition.as_str()),
                _ => None,
            };
            let workforce = recruit.is_some_and(|d| {
                catalog.get(d).behaviors.work.is_some()
                    && (f.workers.len() as u32) < f.rules.workers_at(f.tick).minimum
            });
            let bill: Option<Bill> = match &action {
                Action::Build { definition, .. } => f
                    .find(definition.as_str())
                    .map(|d| bill(items(catalog.get(d)))),
                Action::Produce { .. } => recruit.map(|d| bill(items(catalog.get(d)))),
                Action::Upgrade { actor } => f
                    .get(*actor)
                    .filter(|k| f.buildings.iter().any(|&i| f.at(i).id == k.id))
                    .and_then(|k| f.def(k).upgrade.as_ref())
                    .map(|u| bill(&u.items)),
                Action::Research { research, .. } => catalog
                    .content
                    .rules
                    .research
                    .get(research.as_str())
                    .map(|r| bill(&r.items)),
                _ => None,
            };
            if !workforce
                && bill.is_some_and(|bill| {
                    bill.iter().any(|(item, amount)| {
                        let kept = self
                            .savings
                            .iter()
                            .find(|(i, _)| i == item)
                            .map_or(0, |(_, n)| *n);
                        i64::from(f.balance(item.as_str())) - i64::from(*amount) < i64::from(kept)
                    })
                })
            {
                return false;
            }
        }
        self.b.emit(action, reason)
    }

    /// A worker free enough to build `d`: idle, else gathering empty-handed, else
    /// carrying goods no store takes (old `build`'s choice).
    fn builder(&self, d: &Definition) -> Option<u32> {
        let f = self.b.f;
        let builds = |w: &Known| {
            f.def(w)
                .behaviors
                .work
                .as_ref()
                .is_some_and(|work| work.builds.contains(&d.id))
        };
        let builders: Vec<&Known> = f
            .workers
            .iter()
            .map(|&i| f.at(i))
            .filter(|w| builds(w))
            .collect();
        builders
            .iter()
            .find(|w| f.free(w))
            .or_else(|| {
                builders.iter().find(|w| {
                    matches!(f.order(w), Some(Order::Gather { .. }))
                        && f.cargo(w).is_none()
                        && !w.contained
                        && f.queued(w).is_empty()
                })
            })
            .or_else(|| {
                builders.iter().find(|w| {
                    f.cargo(w).is_some_and(|c| !f.accepts(c.item.as_str()))
                        && f.queued(w).is_empty()
                        && f.order(w).is_none_or(|o| matches!(o, Order::Gather { .. }))
                })
            })
            .map(|w| w.id)
    }

    /// Places `d` near `origin` with an available builder (old `build`). A building that
    /// needs power and finds no powered site extends the network instead (D66).
    fn build(&mut self, def: Def, reason: &str, origin: Pt) -> bool {
        let f = self.b.f;
        let d = f.definition(def);
        let nosite = format!("economy:nosite:{}", d.id);
        if self.b.s.inspected.get(&nosite).is_some_and(|&t| t > f.tick) {
            return false;
        }
        let Some(worker) = self.builder(d) else {
            return false;
        };
        if !f.can_afford(d, &[])
            || !site_free(f, d)
            || f.buildings.len() as u32 >= f.catalog().content.rules.max_buildings
        {
            return false;
        }
        let near = d.placement_near.as_ref();
        let near_radius = near
            .and_then(|n| f.find(n.source.as_str()))
            .map(|s| {
                let source = f.definition(s);
                let (x, y) = resource_center_separation(
                    Extent::of(d.footprint.as_ref()),
                    Extent::of(source.footprint.as_ref()),
                    f64::from(source.construction_clearance.unwrap_or(0)),
                    0.0,
                    0.0,
                );
                x.max(y)
            })
            .unwrap_or(0.0);
        // Rings grow with the footprint and reach further out, so large buildings still
        // find room once the base around the hall fills up.
        let half = d
            .footprint
            .as_ref()
            .map_or(0.0, |fp| f64::from(fp.width.max(fp.depth)) / 2.0);
        let compass = f.geo.compass(f.home);
        for _ in 0..f.rules.limits.placement_candidates {
            let k = self.b.s.placement_cursor % 320;
            self.b.s.placement_cursor = self.b.s.placement_cursor.wrapping_add(1);
            let ring = k / 32;
            let (cx, cy) = compass.direction(k % 32, 32);
            let radius = match near {
                Some(n) => f64::from(n.radius).min(near_radius + f64::from(ring % 3)),
                None => 5.0 + half + f64::from(ring) * 3.0,
            };
            let cursor = Pt::new(origin.x + cx * radius, origin.y + cy * radius);
            if let Some(action) = self.site(def, worker, cursor) {
                return self.emit(action, reason);
            }
        }
        // The rings reach only so far and pass between buildings: a base that fills its
        // ground near home looks over all the open ground it can walk to, nearest first.
        if near.is_none()
            && d.power.is_none()
            && let Some(action) = self.far_site(def, worker, origin)
        {
            return self.emit(action, reason);
        }
        if d.power.is_some() {
            // A building that needs power looks inside the powered discs before the
            // network grows: nearest home first, so the base stays compact.
            let mut inside: Vec<(f64, Pt)> = Vec::new();
            for field in f.input.economy().network().fields(f.me) {
                let centre = Pt::new(f64::from(field.x) / 1000.0, f64::from(field.y) / 1000.0);
                let reach = (field.radius as f64 / 1000.0 - half - 0.5).max(0.0);
                for (ring, share) in [0.35, 0.6, 0.85, 1.0].into_iter().enumerate() {
                    for k in 0..16 {
                        let stagger = 0.5 * (ring % 2) as f64 * std::f64::consts::PI / 8.0;
                        let (cx, cy) = compass.turn(Compass::step(k, 16) + stagger);
                        let p =
                            Pt::new(centre.x + cx * reach * share, centre.y + cy * reach * share);
                        // Centimetres: equal distances stay in the compass's order.
                        inside.push(((dist(p, origin) * 100.0).round(), p));
                    }
                }
            }
            inside.sort_by(|a, b| a.0.total_cmp(&b.0));
            for &(_, cursor) in inside.iter().take(96) {
                if let Some(action) = self.site(def, worker, cursor) {
                    return self.emit(action, reason);
                }
            }
            // A building that still finds no site after the network grew for it waits a
            // while instead of laying den after den.
            let key = format!("economy:extend:{}", d.id);
            let extended = self.b.s.inspected.get(&key).is_none_or(|&t| t <= f.tick)
                && self.extend_network(None);
            if extended {
                self.b.s.inspected.insert(key, f.tick + EXTEND_RETRY_TICKS);
            } else {
                self.b
                    .s
                    .inspected
                    .insert(nosite, f.tick + NO_SITE_RETRY_TICKS);
            }
            return extended;
        }
        // No site anywhere near: the next searches for it wait a little, so a colony
        // with goods to spare does not search the same full base every beat.
        self.b
            .s
            .inspected
            .insert(nosite, f.tick + NO_SITE_RETRY_TICKS);
        false
    }

    /// A site for `def` anywhere on the open, explored ground within [`FAR_REACH`] of
    /// `origin` that is connected to home, on the building lattice and nearest first.
    /// Each search checks [`FAR_BUDGET`] of them and the next one goes on from there, so
    /// a large base is looked over in a few searches; a site found starts it from the
    /// nearest again.
    fn far_site(&mut self, def: Def, worker: u32, origin: Pt) -> Option<Action> {
        let f = self.b.f;
        let geo = f.geo;
        let steps = (FAR_REACH / BUILDING_CELL).ceil() as i32;
        let mut points: Vec<(i64, Pt)> = Vec::new();
        for gy in -steps..=steps {
            for gx in -steps..=steps {
                let p = Pt::new(
                    origin.x + f64::from(gx) * BUILDING_CELL,
                    origin.y + f64::from(gy) * BUILDING_CELL,
                );
                let d = dist(p, origin);
                let open = geo
                    .index(p)
                    .is_some_and(|i| f.land(i) && f.explored(i) > 0 && !f.blocked(i));
                if d <= FAR_REACH && open && geo.connected(f.home, p) {
                    // Centimetres: equal distances stay in row order.
                    points.push(((d * 100.0).round() as i64, p));
                }
            }
        }
        if points.is_empty() {
            return None;
        }
        // Stable: equal distances keep their row-by-row order.
        points.sort_by_key(|&(d, _)| d);
        let start = self.b.s.far_cursor as usize % points.len();
        for k in 0..FAR_BUDGET.min(points.len()) {
            let (_, cursor) = points[(start + k) % points.len()];
            if let Some(action) = self.site(def, worker, cursor) {
                self.b.s.far_cursor = 0;
                return Some(action);
            }
        }
        self.b.s.far_cursor = ((start + FAR_BUDGET) % points.len()) as u32;
        None
    }

    /// The build order for `def` snapped at `cursor`, turned to face home, when the site
    /// is placeable and has not failed lately.
    fn site(&self, def: Def, worker: u32, cursor: Pt) -> Option<Action> {
        let f = self.b.f;
        let d = f.definition(def);
        let home = f.home;
        let p = snap(d, cursor, 0);
        let (dx, dy) = (home.x - p.x, home.y - p.y);
        let r = if dx.abs() > dy.abs() {
            if dx > 0.0 { 90 } else { 270 }
        } else if dy > 0.0 {
            0
        } else {
            180
        };
        let p = snap(d, cursor, r);
        let key = site_key(d.id.as_str(), p.x, p.y, r);
        if self.b.s.failed_sites.get(&key).is_some_and(|&t| t > f.tick) || !placeable(f, def, p, r)
        {
            return None;
        }
        Some(Action::Build {
            actors: vec![worker],
            definition: d.id.clone(),
            position: FoundationPoint {
                x: HalfCells((p.x * 2.0) as u32),
                y: HalfCells((p.y * 2.0) as u32),
                surface: None,
            },
            rotation: Some(r),
            append: None,
        })
    }

    /// Grows the power network (D66) with the cheapest node the workers build: at the
    /// edge of a powered disc, nearest `toward` when given (an unpowered building), else
    /// where it covers the most new ground (the base ran out of powered sites).
    fn extend_network(&mut self, toward: Option<Pt>) -> bool {
        let f = self.b.f;
        let catalog = f.catalog();
        let mut buildable: Vec<&Id> = f
            .workers
            .iter()
            .flat_map(|&w| {
                f.def(f.at(w))
                    .behaviors
                    .work
                    .iter()
                    .flat_map(|work| &work.builds)
            })
            .filter(|id| f.allowed(id.as_str()))
            .collect();
        buildable.sort();
        buildable.dedup();
        let node = buildable
            .iter()
            .filter_map(|id| f.find(id.as_str()))
            .filter(|&d| {
                let dd = catalog.get(d);
                dd.network
                    .as_ref()
                    .is_some_and(|n| n.role == canopy_content::game::NetworkRole::Node)
                    && f.can_afford(dd, &[])
            })
            .min_by_key(|&d| {
                let cost: u32 = items(catalog.get(d)).iter().map(|c| c.amount).sum();
                (cost, d)
            });
        let Some(node) = node else {
            return false;
        };
        let d = catalog.get(node);
        // One node at a time: a rich colony building several things at once would
        // otherwise lay a den for every site it failed to find.
        if !site_free(f, d)
            || f.buildings.len() as u32 >= catalog.content.rules.max_buildings
            || f.buildings
                .iter()
                .any(|&i| f.at(i).construction && f.at(i).def == node)
        {
            return false;
        }
        let Some(worker) = self.builder(d) else {
            return false;
        };
        let fields: Vec<(Pt, f64)> = f
            .input
            .economy()
            .network()
            .fields(f.me)
            .map(|field| {
                (
                    Pt::new(f64::from(field.x) / 1000.0, f64::from(field.y) / 1000.0),
                    field.radius as f64 / 1000.0,
                )
            })
            .collect();
        let extent = Extent::of(d.footprint.as_ref());
        let half = extent.width.max(extent.depth) / 2.0;
        let mut candidates: Vec<(f64, Pt)> = Vec::new();
        let compass = f.geo.compass(f.home);
        for &(centre, radius) in &fields {
            let reach = (radius - half - 1.0).max(0.0);
            for k in 0..16 {
                let (cx, cy) = compass.direction(k, 16);
                let p = Pt::new(centre.x + cx * reach, centre.y + cy * reach);
                let score = match toward {
                    Some(t) => dist(p, t),
                    None => -fields
                        .iter()
                        .map(|&(o, _)| dist(p, o))
                        .fold(f64::INFINITY, f64::min),
                };
                candidates.push(((score * 100.0).round(), p));
            }
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        let limit = f.rules.limits.placement_candidates as usize;
        for &(_, cursor) in candidates.iter().take(limit) {
            if let Some(action) = self.site(node, worker, cursor) {
                return self.emit(action, "Extend the network");
            }
        }
        false
    }
}

/// How far from where it would build a colony looks for open ground once the rings
/// around it are full (cells).
const FAR_REACH: f64 = 128.0;

/// Sites one far search checks.
const FAR_BUDGET: usize = 96;

/// How long a building that grew the network without finding a site waits before it
/// grows the network again.
const EXTEND_RETRY_TICKS: u32 = 2400;

/// How long a building that found no site waits before it searches again.
const NO_SITE_RETRY_TICKS: u32 = 400;

/// The memory key of a colony that has owned a well.
const HAD_WELL: &str = "economy:had-well";

/// Most production buildings a colony adds for goods that pile up.
const MAX_PRODUCERS: usize = 6;

/// Most foundations a colony keeps going at once.
const MAX_SITES: usize = 3;

/// Whether the colony may start `d` now: one foundation at a time, and another beside it
/// only while the goods pile up (twice its cost banked in every good), up to
/// [`MAX_SITES`].
fn site_free(f: &super::frame::Frame, d: &Definition) -> bool {
    let sites = f
        .buildings
        .iter()
        .filter(|&&i| f.at(i).construction)
        .count();
    sites == 0
        || (sites < MAX_SITES
            && items(d)
                .iter()
                .all(|c| f.balance(c.item.as_str()) >= 2 * c.amount.max(100)))
}

fn bill(costs: &[Cost]) -> Bill {
    costs.iter().map(|c| (c.item.clone(), c.amount)).collect()
}

fn harvest_source(d: &Definition) -> Option<&Id> {
    match &d.creation {
        Some(Creation::Harvest { source, .. }) => Some(source),
        _ => None,
    }
}

/// Soldiers per further well: one well first, then one more for every this many.
pub(super) const SOLDIERS_PER_WELL: usize = 10;

/// The next building to place on a resource (`placementOn`, a Substance Well, D62) and
/// the deposit for it: while the colony holds fewer than it wants (one, and one more for
/// every [`SOLDIERS_PER_WELL`] soldiers), the nearest reachable deposit nobody is known to
/// have built on and no enemy is seen near. Farther ones come as the army grows.
fn next_well<'g>(
    f: &'g super::frame::Frame,
    failed: &BTreeMap<String, u32>,
    defs: &[Def],
    army: usize,
) -> Option<(Def, &'g super::geography::ResourceSite)> {
    let catalog = f.catalog();
    for &d in defs {
        let Some(on) = catalog.get(d).placement_on.as_ref() else {
            continue;
        };
        let Some(source) = f.find(on.source.as_str()) else {
            continue;
        };
        let own = f.buildings.iter().filter(|&&i| f.at(i).def == d).count();
        let mut sites: Vec<&super::geography::ResourceSite> = f
            .geo
            .resources
            .iter()
            .filter(|r| r.definition == source)
            .collect();
        if own >= (1 + army / SOLDIERS_PER_WELL).min(sites.len()) {
            continue;
        }
        sites.retain(|s| {
            let key = site_key(catalog.id(d).as_str(), s.point.x, s.point.y, 0);
            f.geo.connected(f.home, s.point)
                && !f.all.iter().any(|b| {
                    b.alive()
                        && dist(b.p, s.point) < 0.01
                        && f.def(b)
                            .placement_on
                            .as_ref()
                            .is_some_and(|o| o.source == on.source)
                })
                && !f.hostiles.iter().any(|&h| dist(f.at(h).p, s.point) < 8.0)
                && failed.get(&key).is_none_or(|&t| t <= f.tick)
        });
        sites.sort_by(|a, b| {
            dist(a.point, f.home)
                .total_cmp(&dist(b.point, f.home))
                .then_with(|| a.id.cmp(&b.id))
        });
        if let Some(site) = sites.first() {
            return Some((d, site));
        }
    }
    None
}

/// Places the next wanted well on its deposit (D62): with the deposit in sight, the
/// nearest available worker builds it; otherwise one walks out to see it.
fn wells(p: &mut Planner, defs: &[Def], army: usize) -> bool {
    let f = p.b.f;
    let Some((def, site)) = next_well(f, &p.b.s.failed_sites, defs, army) else {
        return false;
    };
    let d = f.definition(def);
    if !f.can_afford(d, &[]) || !site_free(f, d) {
        return false;
    }
    let builds = |w: &Known| {
        f.def(w)
            .behaviors
            .work
            .as_ref()
            .is_some_and(|work| work.builds.contains(&d.id))
    };
    let walking_out =
        |w: &Known| matches!(f.order(w), Some(Order::Move { .. })) && f.queued(w).is_empty();
    let available = |w: &Known| {
        f.free(w)
            || walking_out(w)
            || (matches!(f.order(w), Some(Order::Gather { .. }))
                && f.cargo(w).is_none()
                && f.queued(w).is_empty()
                && !w.contained)
    };
    let worker = f
        .workers
        .iter()
        .map(|&i| f.at(i))
        .filter(|w| builds(w) && available(w))
        .min_by(|a, b| {
            dist(a.p, site.point)
                .total_cmp(&dist(b.p, site.point))
                .then(a.id.cmp(&b.id))
        })
        .map(|w| (w.id, w.p));
    let Some((worker, at)) = worker else {
        return false;
    };
    let source = f.find(d.placement_on.as_ref().map_or("", |on| on.source.as_str()));
    let seen = f
        .resources
        .iter()
        .map(|&i| f.at(i))
        .any(|r| !r.remembered && Some(r.def) == source && dist(r.p, site.point) < 0.01);
    if seen {
        return p.emit(
            Action::Build {
                actors: vec![worker],
                definition: d.id.clone(),
                position: FoundationPoint {
                    x: HalfCells((site.point.x * 2.0).round() as u32),
                    y: HalfCells((site.point.y * 2.0).round() as u32),
                    surface: None,
                },
                rotation: Some(0),
                append: None,
            },
            format!("Build {} on the nearest free deposit", d.name),
        );
    }
    // Out of sight: walk a worker there first (it builds on arrival, next beat).
    if dist(at, site.point) < 6.0
        || p.b
            .s
            .inspected
            .get("economy:well")
            .is_some_and(|&t| t > f.tick)
    {
        return false;
    }
    let index = f.index_of(worker).expect("known");
    let destination = f.nearest_safe(site.point, &[index]);
    if p.emit(
        Action::Move {
            actors: vec![worker],
            destination: f.geo.cell_point(destination),
            attack_move: None,
            append: None,
        },
        format!("Send a worker to claim a deposit with {}", d.name),
    ) {
        p.b.s.inspected.insert("economy:well".into(), f.tick + 1200);
        return true;
    }
    false
}

/// A field claimed by a new main drop-off: the hall to build and the middle of the
/// field's harvest sites.
#[derive(Debug, Clone, Copy)]
pub(super) struct Expansion {
    pub hall: Def,
    pub point: Pt,
    /// Strength of the camps not yet cleared that hold the field.
    pub guard: f64,
}

/// Goods each gatherer's field must still hold near the colony's drop-offs (about six
/// minutes of its trips); below that a new hall goes up at the next field, so the colony
/// never runs dry.
const EXPANSION_RESERVE_PER_GATHERER: u32 = 600;
/// Harvest sites this close together form one field.
const FIELD_RADIUS: f64 = 8.0;
/// Camps this close to a field hold it.
pub(super) const GUARD_RADIUS: f64 = 24.0;

/// The next field to claim (any race, from its data): the cheapest drop-off that trains
/// workers and declares the good gathered around it (`storage.gathering`), once the known
/// sources of that good near the colony's drop-offs run low. The field is the nearest
/// reachable one away from the colony's drop-offs, every other start and known enemy
/// buildings, and not seen spent, counting the strength of the camps that hold it as
/// distance; the hall waits until the army has cleared them.
pub(super) fn expansion(
    f: &super::frame::Frame,
    camps: &BTreeMap<String, super::state::CampMemory>,
) -> Option<Expansion> {
    let catalog = f.catalog();
    let builds: Vec<&Id> = f
        .workers
        .iter()
        .flat_map(|&w| {
            f.def(f.at(w))
                .behaviors
                .work
                .iter()
                .flat_map(|work| &work.builds)
        })
        .filter(|id| f.allowed(id.as_str()))
        .collect();
    let trains_worker = |d: &Definition| {
        d.behaviors.production.as_ref().is_some_and(|prod| {
            prod.outputs.iter().any(|id| {
                f.find(id.as_str())
                    .is_some_and(|o| catalog.get(o).behaviors.work.is_some())
            })
        })
    };
    let (hall, gathering) = builds
        .iter()
        .filter_map(|id| f.find(id.as_str()))
        .filter_map(|d| {
            let dd = catalog.get(d);
            let storage = dd.behaviors.storage.as_ref()?;
            (storage.dropoff == Some(true) && trains_worker(dd))
                .then_some((d, storage.gathering.as_ref()?))
        })
        .min_by_key(|&(d, _)| {
            (
                items(catalog.get(d)).iter().map(|c| c.amount).sum::<u32>(),
                d,
            )
        })?;
    let source = f
        .find(gathering.item.as_str())
        .and_then(|i| harvest_source(catalog.get(i)))
        .and_then(|s| f.find(s.as_str()))?;
    let reach = gathering.radius;
    if f.buildings
        .iter()
        .any(|&i| f.at(i).construction && f.at(i).def == hall)
    {
        return None;
    }
    let halls: Vec<Pt> = f
        .buildings
        .iter()
        .map(|&i| f.at(i))
        .filter(|b| {
            f.def(b)
                .behaviors
                .storage
                .as_ref()
                .is_some_and(|s| s.dropoff == Some(true) && s.accepts.contains(&gathering.item))
        })
        .map(|b| b.p)
        .collect();
    let near_hall = |p: Pt| halls.iter().any(|&h| dist(h, p) < reach);
    let remaining: u32 = f
        .resources
        .iter()
        .map(|&i| f.at(i))
        .filter(|r| catalog.family(r.def) == source && near_hall(r.p))
        .filter_map(|r| r.resource.map(|r| r.amount))
        .sum();
    let gatherers = f
        .workers
        .iter()
        .map(|&i| f.at(i))
        .filter(|w| {
            matches!(f.order(w), Some(Order::Gather { target })
                if f.get(target.0).is_some_and(|r| catalog.family(r.def) == source))
        })
        .count() as u32;
    // An expanding style claims its second field early (D75); otherwise a field is
    // claimed as the first runs low.
    let early = f
        .rules
        .early_expansion
        .is_some_and(|n| f.workers.len() as u32 >= n && halls.len() < 2);
    if !early && remaining >= EXPANSION_RESERVE_PER_GATHERER * gatherers.max(8) {
        return None;
    }
    // Fields: each harvest site joins the first field whose middle is near, in map order.
    let mut fields: Vec<(f64, f64, u32)> = Vec::new();
    for r in f
        .geo
        .resources
        .iter()
        .filter(|r| catalog.family(r.definition) == source)
    {
        let joined = fields.iter_mut().find(|(x, y, n)| {
            let middle = Pt::new(*x / f64::from(*n), *y / f64::from(*n));
            dist(middle, r.point) < FIELD_RADIUS
        });
        match joined {
            Some((x, y, n)) => {
                *x += r.point.x;
                *y += r.point.y;
                *n += 1;
            }
            None => fields.push((r.point.x, r.point.y, 1)),
        }
    }
    let enemy_buildings: Vec<Pt> = f
        .all
        .iter()
        .filter(|e| {
            e.owner != Owner::Nobody
                && e.owner != f.me
                && e.hostile != Some(false)
                && f.def(e).kind == Kind::Building
                && e.alive()
        })
        .map(|e| e.p)
        .collect();
    let spent = |p: Pt| {
        f.visible(p)
            && !f.resources.iter().map(|&i| f.at(i)).any(|r| {
                catalog.family(r.def) == source
                    && dist(r.p, p) < FIELD_RADIUS
                    && r.resource.is_some_and(|r| r.amount > 0)
            })
    };
    let guard = |p: Pt| -> f64 {
        f.geo
            .camps
            .iter()
            .filter(|c| {
                dist(c.point, p) < GUARD_RADIUS
                    && camps
                        .get(&c.id)
                        .is_none_or(|m| m.status != super::state::CampStatus::Cleared)
            })
            .map(|c| {
                c.composition
                    .iter()
                    .map(|&d| f.nominal_power(f.definition(d), None, None, None, None))
                    .sum::<f64>()
            })
            .sum()
    };
    fields
        .into_iter()
        .map(|(x, y, n)| Pt::new(x / f64::from(n), y / f64::from(n)))
        .filter(|&p| {
            !near_hall(p)
                && f.geo.connected(f.home, p)
                && !f
                    .geo
                    .starts
                    .iter()
                    .any(|&s| dist(s, f.home) > 24.0 && dist(s, p) < reach)
                && !enemy_buildings.iter().any(|&b| dist(b, p) < reach)
                && !spent(p)
        })
        .map(|p| (p, guard(p)))
        .min_by(|a, b| {
            let score = |(p, g): (Pt, f64)| dist(p, f.home) + g * 0.6;
            score(*a)
                .total_cmp(&score(*b))
                .then(a.0.x.total_cmp(&b.0.x))
                .then(a.0.y.total_cmp(&b.0.y))
        })
        .map(|(point, guard)| Expansion { hall, point, guard })
}

/// Claims the next field (see [`expansion`]): a worker walks out to see it, and once it is
/// in sight and clear of hostiles the hall goes up beside it, nearest home first.
fn expand(p: &mut Planner, e: Expansion) -> bool {
    let f = p.b.f;
    let d = f.definition(e.hall);
    if !f.can_afford(d, &[]) || !site_free(f, d) {
        return false;
    }
    // Camp creatures or enemies holding it are the army's to clear first (strategy).
    if e.guard > 0.0 || f.hostiles.iter().any(|&h| dist(f.at(h).p, e.point) < 10.0) {
        return false;
    }
    let Some(worker) = p.builder(d) else {
        return false;
    };
    let half = d
        .footprint
        .as_ref()
        .map_or(0.0, |fp| f64::from(fp.width.max(fp.depth)) / 2.0);
    // A base's hall spot beside the field first (D167): the map says where the hall goes.
    let mut spots: Vec<Pt> = f
        .geo
        .halls
        .iter()
        .copied()
        .filter(|&h| dist(h, e.point) < 3.0 * half + FIELD_RADIUS + 8.0)
        .collect();
    spots.sort_by(|a, b| {
        dist(*a, e.point)
            .total_cmp(&dist(*b, e.point))
            .then(a.x.total_cmp(&b.x))
            .then(a.y.total_cmp(&b.y))
    });
    // A hall spot on the far side of the field can stay partly in the fog after the field
    // is seen, and a site with unexplored cells is never placeable: look at it too.
    let unexplored = |q: Pt| f.geo.index(q).is_none_or(|i| f.explored(i) == 0);
    let unseen_spot = spots.first().copied().filter(|&s| {
        let r = (half - 0.5).max(0.0);
        [(-r, -r), (r, -r), (-r, r), (r, r)]
            .iter()
            .any(|&(dx, dy)| unexplored(Pt::new(s.x + dx, s.y + dy)))
    });
    if !f.visible(e.point) || unseen_spot.is_some() {
        if p.b
            .s
            .inspected
            .get("economy:expansion")
            .is_some_and(|&t| t > f.tick)
        {
            return false;
        }
        let Some(index) = f.index_of(worker) else {
            return false;
        };
        // Beside the hall spot on the side facing home, not on it: a worker standing in
        // the footprint would block the site it came to see.
        let look = match unseen_spot {
            Some(s) if f.visible(e.point) => {
                let (dx, dy) = (f.home.x - s.x, f.home.y - s.y);
                let l = (dx * dx + dy * dy).sqrt().max(1.0);
                Pt::new(s.x + dx / l * (half + 3.0), s.y + dy / l * (half + 3.0))
            }
            _ => e.point,
        };
        let destination = f.nearest_safe(look, &[index]);
        if p.emit(
            Action::Move {
                actors: vec![worker],
                destination: f.geo.cell_point(destination),
                attack_move: None,
                append: None,
            },
            "Send a worker to see the next field",
        ) {
            p.b.s
                .inspected
                .insert("economy:expansion".into(), f.tick + 1600);
            return true;
        }
        return false;
    }
    let compass = f.geo.compass(f.home);
    for spot in spots {
        if let Some(action) = p.site(e.hall, worker, spot) {
            return p.emit(action, "Expand to a new field");
        }
    }
    // The nearest ring the field's clearance allows, on the side facing home first.
    for ring in 0..6 {
        let radius = half + 4.0 + f64::from(ring) * 1.5;
        let mut sites: Vec<(f64, Pt)> = (0..32)
            .map(|k| {
                let (x, y) = compass.direction(k, 32);
                let q = Pt::new(e.point.x + x * radius, e.point.y + y * radius);
                // Centimetres: equal distances stay in the compass's order.
                ((dist(q, f.home) * 100.0).round(), q)
            })
            .collect();
        sites.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(_, cursor) in &sites {
            if let Some(action) = p.site(e.hall, worker, cursor) {
                return p.emit(action, "Expand to a new field");
            }
        }
    }
    false
}

/// The economy pass (old `economy`).
pub fn economy(b: &mut Beat) {
    let _span = tracing::trace_span!("ai economy").entered();
    let mut p = Planner {
        b,
        savings: Vec::new(),
    };
    run(&mut p);
}

/// What one economy pass knows of its colony: the frame's own entities sorted by role,
/// what its workers may build, its queues and the goods those queues still need.
struct Colony<'f, 'a> {
    f: &'f Frame<'a>,
    catalog: &'a Catalog,
    rules: &'a AiRules,
    tick: u32,
    content: &'a canopy_content::Content,
    definitions: &'a [Definition],
    workers: Vec<&'f Known<'a>>,
    army: Vec<&'f Known<'a>>,
    buildings: Vec<&'f Known<'a>>,
    /// Finished buildings.
    ready: Vec<&'f Known<'a>>,
    /// Finished buildings that train the race's recruits.
    barracks: Vec<&'f Known<'a>>,
    /// What its workers may build and the mission's tech allows.
    defs: Vec<Def>,
    houses: Vec<Def>,
    /// Buildings that train the race's recruits.
    producers: Vec<Def>,
    sanctuary: Option<Def>,
    forest: Option<Def>,
    /// Queued training other than workers, and queued workers.
    queues: Vec<Def>,
    worker_queues: Vec<Def>,
    /// The goods queued training still needs beyond what its buildings hold.
    promised: Bill,
    /// Supply with all queued training counted as committed.
    supply: supply::Supply,
    w: &'a AiWorkers,
    /// Workers wanted for income.
    income_need: u32,
    has_producer: bool,
}

impl<'f, 'a> Colony<'f, 'a> {
    fn new(f: &'f Frame<'a>) -> Self {
        let catalog = f.catalog();
        let rules = f.rules;
        let tick = f.tick;
        let content = &catalog.content;
        let definitions = &content.definitions;
        let def_of = |id: &Id| f.find(id.as_str());
        let get = |id: &Id| def_of(id).map(|d| catalog.get(d));
        let workers: Vec<&Known> = f.workers.iter().map(|&i| f.at(i)).collect();
        let army: Vec<&Known> = f.army.iter().map(|&i| f.at(i)).collect();
        let buildings: Vec<&Known> = f.buildings.iter().map(|&i| f.at(i)).collect();
        let mut buildable: Vec<&Id> = workers
            .iter()
            .flat_map(|w| f.def(w).behaviors.work.iter().flat_map(|work| &work.builds))
            .collect();
        buildable.sort();
        buildable.dedup();
        // What the mission's tech forbids is never planned for: a step waiting on it would
        // wait forever.
        let open = |id: &Id| f.allowed(id.as_str());
        let defs: Vec<Def> = (0..definitions.len())
            .map(|i| Def(i as u16))
            .filter(|&d| buildable.binary_search(&catalog.id(d)).is_ok() && open(catalog.id(d)))
            .collect();
        let houses: Vec<Def> = defs
            .iter()
            .copied()
            .filter(|&d| {
                let d = catalog.get(d);
                d.supply_provided.is_some_and(|s| s > 0) && d.behaviors.production.is_none()
            })
            .collect();
        let producers: Vec<Def> = defs
            .iter()
            .copied()
            .filter(|&d| {
                catalog
                    .get(d)
                    .behaviors
                    .production
                    .as_ref()
                    .is_some_and(|prod| {
                        prod.mode == ProductionMode::Queued
                            && f.recruits().any(|c| prod.outputs.contains(&c.definition))
                    })
            })
            .collect();
        let sanctuary = defs
            .iter()
            .copied()
            .find(|&d| catalog.get(d).behaviors.revival.is_some());
        let forest = defs.iter().copied().find(|&d| {
            catalog
                .get(d)
                .behaviors
                .production
                .as_ref()
                .is_some_and(|prod| {
                    prod.outputs.iter().any(|id| {
                        get(id).is_some_and(|o| matches!(o.creation, Some(Creation::Plant { .. })))
                    })
                })
        });
        let mut queues: Vec<Def> = Vec::new();
        let mut worker_queues: Vec<Def> = Vec::new();
        for b in &buildings {
            for q in f.queue(b) {
                if catalog.get(q.definition).behaviors.work.is_some() {
                    worker_queues.push(q.definition);
                } else {
                    queues.push(q.definition);
                }
            }
        }
        let supply = f.colony.supply;
        let mut promised: Bill = Vec::new();
        for b in &buildings {
            let mut bill: BTreeMap<&Id, u32> = BTreeMap::new();
            let mut order: Vec<&Id> = Vec::new();
            for q in f.queue(b) {
                for c in items(catalog.get(q.definition)) {
                    if !bill.contains_key(&c.item) {
                        order.push(&c.item);
                    }
                    *bill.entry(&c.item).or_default() += c.amount;
                }
            }
            let inventory = f.own_entity(b).map(|e| &e.inventory);
            for id in order {
                let n = bill[id];
                let held = inventory.and_then(|inv| inv.get(id)).copied().unwrap_or(0);
                let more = n.saturating_sub(held);
                match promised.iter_mut().find(|(i, _)| i == id) {
                    Some((_, v)) => *v += more,
                    None => promised.push((id.clone(), more)),
                }
            }
        }
        let ready: Vec<&Known> = buildings
            .iter()
            .copied()
            .filter(|b| !b.construction)
            .collect();
        let barracks: Vec<&Known> = ready
            .iter()
            .copied()
            .filter(|b| producers.contains(&b.def))
            .collect();
        // The AI plans for its whole queue, not only the training that holds supply.
        let supply = supply::Supply {
            committed: supply.committed + supply.waiting,
            available: supply.available.saturating_sub(supply.waiting),
            ..supply
        };

        let w = rules.workers_at(tick);
        Self {
            f,
            catalog,
            rules,
            tick,
            content,
            definitions,
            income_need: w.maximum.min(w.target + army.len() as u32 / 4),
            has_producer: buildings.iter().any(|b| producers.contains(&b.def)),
            w,
            workers,
            army,
            buildings,
            ready,
            barracks,
            defs,
            houses,
            producers,
            sanctuary,
            forest,
            queues,
            worker_queues,
            promised,
            supply,
        }
    }

    fn def_of(&self, id: &Id) -> Option<Def> {
        self.f.find(id.as_str())
    }

    fn get(&self, id: &Id) -> Option<&'a Definition> {
        self.def_of(id).map(|d| self.catalog.get(d))
    }

    /// Whether the mission's tech allows `id`: what it forbids is never planned for, as a
    /// step waiting on it would wait forever.
    fn open(&self, id: &Id) -> bool {
        self.f.allowed(id.as_str())
    }

    fn trains_worker(&self, d: &Definition) -> bool {
        d.behaviors.production.as_ref().is_some_and(|prod| {
            prod.outputs
                .iter()
                .any(|id| self.get(id).is_some_and(|o| o.behaviors.work.is_some()))
        })
    }

    fn builds(&self, w: &Known, d: Def) -> bool {
        self.f
            .def(w)
            .behaviors
            .work
            .as_ref()
            .is_some_and(|work| work.builds.contains(self.catalog.id(d)))
    }

    fn admitted(&self, d: &Definition) -> bool {
        supply::admission(&self.supply, d.supply_cost.unwrap_or(0), None).is_none()
    }

    /// Trains a worker at a hall with room while income wants one, keeping `reserve`.
    fn train_worker(&self, p: &mut Planner, reserve: &Bill) -> bool {
        let cx = self;

        let Colony {
            f,
            ref workers,
            ref ready,
            ref worker_queues,
            income_need,
            ..
        } = *cx;
        if (workers.len() + worker_queues.len()) as u32 >= income_need {
            return false;
        }
        for hall in ready {
            let Some(output) = f.def(hall).behaviors.production.as_ref().and_then(|prod| {
                prod.outputs
                    .iter()
                    .find(|id| cx.get(id).is_some_and(|o| o.behaviors.work.is_some()))
            }) else {
                continue;
            };
            let e = f.own_entity(hall);
            // A worker queued behind research would wait for it (D72).
            if e.is_some_and(|e| e.upgrade.is_some())
                || f.queue(hall).len() >= 2
                || f.researching(hall)
            {
                continue;
            }
            let Some(d) = cx.get(output) else {
                continue;
            };
            if cx.admitted(d)
                && f.can_afford(d, reserve)
                && p.emit(
                    Action::Produce {
                        actor: hall.id,
                        definition: output.clone(),
                    },
                    "Train a worker for the economy",
                )
            {
                return true;
            }
        }
        false
    }

    /// Whether upgrading `d` opens something: more hero room the roster needs, or a
    /// building that research or another building requires.
    fn useful_upgrade(&self, h: &Heroes, d: &Definition) -> bool {
        let cx = self;
        let Heroes {
            ref roster,
            choices: ref hero_choices,
            ..
        } = *h;

        let Colony {
            catalog,
            content,
            definitions,
            ..
        } = *cx;
        let fulfils = &self.f.input.economy().tables().fulfils;
        let Some(upgrade) = d.upgrade.as_ref().filter(|u| cx.open(&u.target)) else {
            return false;
        };
        let Some(target_def) = cx.def_of(&upgrade.target) else {
            return false;
        };
        let target = catalog.get(target_def);
        if target.hero_capacity.unwrap_or(0) <= d.hero_capacity.unwrap_or(0) {
            return true;
        }
        if !hero_choices.is_empty()
            && roster.used() >= roster.capacity as usize
            && target.hero_capacity.unwrap_or(0) > roster.capacity
        {
            return true;
        }
        let own = cx
            .def_of(&d.id)
            .map_or(&[][..], |d| fulfils[usize::from(d.0)].as_slice());
        let added: Vec<&Id> = fulfils[usize::from(target_def.0)]
            .iter()
            .filter(|x| !own.contains(x))
            .map(|&x| catalog.id(x))
            .collect();
        let needs = |requires: &Option<Vec<Id>>| {
            requires
                .as_ref()
                .is_some_and(|r| r.iter().any(|id| added.contains(&id)))
        };
        definitions.iter().any(|x| needs(&x.requires))
            || content.rules.research.values().any(|r| needs(&r.requires))
    }
}

/// The hero the colony recruits next, where, and the academy it still needs for it.
struct Heroes<'f, 'a> {
    roster: Roster,
    choices: Vec<Def>,
    recruit: Option<Def>,
    trainer: Option<&'f Known<'a>>,
    academy: Option<Def>,
}

fn heroes<'f, 'a>(cx: &Colony<'f, 'a>) -> Heroes<'f, 'a> {
    let Colony {
        f,
        catalog,
        definitions,
        ref buildings,
        ref ready,
        ref defs,
        ..
    } = *cx;
    let roster = Roster::of(f.input.state, catalog, f.me);
    let hero_buildings: Vec<Def> = (0..definitions.len())
        .map(|i| Def(i as u16))
        .filter(|&d| {
            let dd = catalog.get(d);
            dd.behaviors.production.as_ref().is_some_and(|prod| {
                prod.mode == ProductionMode::Queued
                    && prod
                        .outputs
                        .iter()
                        .any(|id| cx.get(id).is_some_and(|o| o.is_hero()))
            }) && (defs.contains(&d) || ready.iter().any(|b| b.def == d))
        })
        .collect();
    let mut hero_choices: Vec<Def> = Vec::new();
    for &d in &hero_buildings {
        for id in &catalog
            .get(d)
            .behaviors
            .production
            .as_ref()
            .expect("production")
            .outputs
        {
            if let Some(o) = cx.def_of(id)
                && !hero_choices.contains(&o)
            {
                hero_choices.push(o);
            }
        }
    }
    hero_choices.retain(|&d| {
        let d = catalog.get(d);
        d.is_hero() && !roster.definitions.contains(&d.id) && cx.open(&d.id)
    });
    hero_choices.sort_by(|&a, &b| {
        let (da, db) = (catalog.get(a), catalog.get(b));
        da.display_order
            .unwrap_or(0)
            .cmp(&db.display_order.unwrap_or(0))
            .then(a.cmp(&b))
    });
    let recruit = hero_choices.iter().copied().find(|&d| {
        supply::hero_admission(catalog, d, &roster).is_none()
            && f.available(catalog.get(d).requires.as_deref())
    });
    let trainer = recruit.and_then(|r| {
        let rid = catalog.id(r);
        ready.iter().copied().find(|b| {
            let Some(e) = f.own_entity(b) else {
                return false;
            };
            let prod = f.def(b).behaviors.production.as_ref();
            e.upgrade.is_none()
                && !e.production.as_ref().is_some_and(|p| p.paused)
                && prod.is_some_and(|prod| {
                    prod.outputs.contains(rid)
                        && prod
                            .queue_capacity
                            .is_some_and(|c| (lane_size(e) as u32) < c)
                })
        })
    });
    let academy = recruit.and_then(|r| {
        let rid = catalog.id(r);
        hero_buildings.iter().copied().find(|&d| {
            defs.contains(&d)
                && catalog
                    .get(d)
                    .behaviors
                    .production
                    .as_ref()
                    .is_some_and(|prod| prod.outputs.contains(rid))
                && !buildings.iter().any(|b| b.def == d)
        })
    });
    Heroes {
        roster,
        choices: hero_choices,
        recruit,
        trainer,
        academy,
    }
}

fn run(p: &mut Planner) {
    let c = Colony::new(p.b.f);
    if resume_foundations(p, &c) || rebuild_hall(p, &c) || repair_network(p, &c) {
        return;
    }
    let mut promised = c.promised.clone();
    if expand_supply(p, &c, &promised) || revive_fallen(p, &c, &promised) {
        return;
    }
    plan_force(p, &c);
    let below_minimum = ((c.workers.len() + c.worker_queues.len()) as u32) < c.w.minimum;
    if (below_minimum && c.train_worker(p, &promised)) || first_producer(p, &c, &promised) {
        return;
    }
    let h = heroes(&c);
    let f = c.f;
    let threatened = f.hostiles.iter().any(|&i| dist(f.at(i).p, f.home) < 32.0);
    if restore_well(p, &c, threatened) {
        return;
    }
    // A colony whose fields run low claims the next one before anything else; the goods
    // for the hall are kept from recruits meanwhile.
    if let Some(e) = expansion(f, &p.b.s.camps) {
        if expand(p, e) {
            return;
        }
        for cost in items(c.catalog.get(e.hall)) {
            add_max(&mut promised, &cost.item, cost.amount);
        }
    }
    // Invest only after a fighting force exists and no observed enemy threatens home.
    if c.army.len() as u32 >= c.rules.invest_army
        && c.workers.len() as u32 >= c.w.minimum
        && !threatened
        && invest(p, &c, &h, &promised)
    {
        return;
    }
    let mut reserve = promised.clone();
    if c.army.len() >= 8 && !threatened {
        keep_for_investment(p, &c, &h, &mut reserve);
    }
    if raise_tower(p, &c, &promised)
        || train_army(p, &c, &mut reserve)
        || prepare_sanctuary(p, &c, &reserve)
        || replenish_timber(p, &c, &reserve)
        || add_throughput(p, &c, &promised)
        || c.train_worker(p, &reserve)
    {
        return;
    }
    p.b.s.plan.economy = format!(
        "{} workers, {} army; {} training orders",
        c.workers.len(),
        c.army.len(),
        c.queues.len()
    );
    harvesting(p, &c.workers);
}

/// Resumes a foundation nobody builds: the simulation never takes an idle worker on the
/// player's behalf.
fn resume_foundations(p: &mut Planner, cx: &Colony) -> bool {
    let Colony {
        f,
        ref workers,
        ref buildings,
        ..
    } = *cx;
    for project in buildings.iter().filter(|b| b.construction) {
        let target = crate::entity::EntityId(project.id);
        let staffed = workers.iter().any(|w| {
            matches!(f.order(w), Some(Order::Construct { target: t }) if *t == target)
                || f.queued(w)
                    .iter()
                    .any(|o| matches!(o, Order::Construct { target: t } if *t == target))
        });
        if staffed {
            continue;
        }
        let eligible: Vec<&&Known> = workers
            .iter()
            .filter(|w| cx.builds(w, project.def))
            .collect();
        let builder = eligible.iter().find(|w| f.free(w)).or_else(|| {
            eligible.iter().find(|w| {
                matches!(f.order(w), Some(Order::Gather { .. }))
                    && f.cargo(w).is_none()
                    && f.queued(w).is_empty()
            })
        });
        if let Some(builder) = builder
            && p.emit(
                Action::Construct {
                    actors: vec![builder.id],
                    target: project.id,
                    append: None,
                },
                "Resume an unfinished foundation",
            )
        {
            return true;
        }
    }
    false
}

/// Rebuilds worker production and the main drop-off when none stands.
fn rebuild_hall(p: &mut Planner, cx: &Colony) -> bool {
    let Colony {
        f,
        catalog,
        ref buildings,
        ref defs,
        ..
    } = *cx;
    let hall = defs
        .iter()
        .copied()
        .find(|&d| cx.trains_worker(catalog.get(d)));
    if let Some(hall) = hall
        && !buildings.iter().any(|b| cx.trains_worker(f.def(b)))
    {
        // Keep the wallet for recovery while the bounded site search continues.
        p.build(
            hall,
            "Rebuild worker production and the main drop-off",
            f.home,
        );
        return true;
    }
    false
}

/// Builds a node towards a building cut off from the network (a node lost).
fn repair_network(p: &mut Planner, cx: &Colony) -> bool {
    let Colony { f, ref ready, .. } = *cx;
    if let Some(cut) = ready.iter().find(|b| f.unpowered(b))
        && p.extend_network(Some(cut.p))
    {
        return true;
    }
    false
}

/// Builds a house before the queued training fills supply; planned capacity prevents
/// duplicates.
fn expand_supply(p: &mut Planner, cx: &Colony, promised: &Bill) -> bool {
    let Colony {
        f,
        catalog,
        ref buildings,
        ref houses,
        supply,
        ..
    } = *cx;
    let planned: u32 = buildings
        .iter()
        .filter(|b| b.construction)
        .map(|b| f.def(b).supply_provided.unwrap_or(0))
        .sum();
    if supply.capacity < supply.limit
        && supply.committed + 4 > supply.limit.min(supply.capacity + planned)
        && let Some(house) = houses
            .iter()
            .copied()
            .find(|&d| f.can_afford(catalog.get(d), promised))
        && p.build(house, "Expand colony supply", f.home)
    {
        return true;
    }
    false
}

/// Revives a fallen hero at an altar with room, or builds a sanctuary for it; saves for
/// what it cannot pay yet.
fn revive_fallen(p: &mut Planner, cx: &Colony, promised: &Bill) -> bool {
    let Colony {
        f,
        catalog,
        ref buildings,
        ref ready,
        sanctuary,
        ..
    } = *cx;
    for hero in f.fallen.iter() {
        // A hero returning through an ability is not revived at a building.
        let returning = hero
            .links
            .as_ref()
            .is_some_and(|l| l.spell_return.is_some());
        if returning
            || buildings.iter().any(|b| {
                f.own_entity(b)
                    .and_then(|e| e.revival.as_ref())
                    .is_some_and(|r| r.queue.iter().any(|q| q.hero == hero.id))
            })
        {
            continue;
        }
        let altar = ready.iter().find(|b| {
            let Some(e) = f.own_entity(b) else {
                return false;
            };
            e.revival.is_some()
                && f.def(b)
                    .behaviors
                    .revival
                    .as_ref()
                    .is_some_and(|r| (lane_size(e) as u32) < r.queue_capacity)
        });
        let hero_def = catalog.get(hero.definition);
        if let Some(altar) = altar.filter(|_| cx.admitted(hero_def)) {
            let level =
                crate::stats::Stats::of(catalog, hero, crate::stats::research(f.input.state, f.me))
                    .level;
            let policy = f.def(altar).behaviors.revival.as_ref().expect("revival");
            let (terms, _) = revival::terms(policy, level);
            if terms.iter().all(|(item, n)| f.balance(item.as_str()) >= *n)
                && p.emit(
                    Action::Revive {
                        actor: altar.id,
                        hero: hero.id.0,
                    },
                    "Restore our veteran hero",
                )
            {
                return true;
            }
            p.savings = terms;
            break;
        } else if altar.is_none()
            && let Some(sanctuary) = sanctuary
            && !buildings
                .iter()
                .any(|b| f.def(b).behaviors.revival.is_some())
        {
            if f.can_afford(catalog.get(sanctuary), promised)
                && p.build(sanctuary, "Build a sanctuary for the fallen hero", f.home)
            {
                return true;
            }
            p.savings = bill(items(catalog.get(sanctuary)));
            break;
        }
    }
    false
}

/// Sets the workers and army the colony plans for: the army grows with the workers and
/// with the pressure of enemies seen near home.
fn plan_force(p: &mut Planner, cx: &Colony) {
    let Colony {
        f,
        catalog,
        rules,
        tick,
        ref workers,
        w,
        income_need,
        ..
    } = *cx;
    p.b.s.plan.workers = income_need;
    let pressure: f64 =
        p.b.s
            .sightings
            .iter()
            .filter(|e| {
                dist(f.geo.from_place(&e.point), f.home) < 40.0
                    && catalog.get(e.definition).behaviors.camp_defense.is_none()
                    && tick - e.seen < 400
            })
            .map(|e| {
                f.nominal_power(
                    catalog.get(e.definition),
                    Some(f64::from(e.hp)),
                    None,
                    None,
                    None,
                )
            })
            .sum();
    let recruits: Vec<_> = f.recruits().collect();
    let typical = if recruits.is_empty() {
        0.0
    } else {
        recruits
            .iter()
            .map(|c| {
                cx.get(&c.definition)
                    .map_or(0.0, |d| f.nominal_power(d, None, None, None, None))
            })
            .sum::<f64>()
            / recruits.len() as f64
    };
    let a = &rules.army;
    let wanted = (workers.len() as u32).saturating_sub(w.minimum) * rules.army_per_worker;
    let pressured = (pressure / typical.max(1.0) * 1.3).ceil() as u32;
    p.b.s.plan.army = a.maximum.min(a.minimum.max(wanted).max(pressured));
}

/// Builds the first building that trains recruits.
fn first_producer(p: &mut Planner, cx: &Colony, promised: &Bill) -> bool {
    let Colony {
        f,
        catalog,
        ref producers,
        has_producer,
        ..
    } = *cx;
    if !has_producer
        && let Some(d) = producers
            .iter()
            .copied()
            .find(|&d| f.can_afford(catalog.get(d), promised))
        && p.build(d, "Establish army production", f.home)
    {
        return true;
    }
    false
}

/// A colony that lost its last well puts one back as soon as a free deposit is safe and
/// home is quiet, whatever its army: it cannot advance without one (D62). The first well
/// still waits for a fighting force ([`invest`]).
fn restore_well(p: &mut Planner, cx: &Colony, threatened: bool) -> bool {
    let Colony {
        f,
        tick,
        ref workers,
        ref army,
        ref buildings,
        ref defs,
        w,
        ..
    } = *cx;
    let has_well = buildings.iter().any(|b| f.def(b).placement_on.is_some());
    if has_well {
        p.b.s.inspected.insert(HAD_WELL.into(), tick);
    } else if p.b.s.inspected.contains_key(HAD_WELL)
        && workers.len() as u32 >= w.minimum
        && !threatened
        && wells(p, defs, army.len())
    {
        return true;
    }
    false
}

/// Spends on the colony's advance: a hero and its academy, outposts, wells, upgrades,
/// advanced production, the research building and research.
fn invest(p: &mut Planner, cx: &Colony, h: &Heroes, promised: &Bill) -> bool {
    if recruit_hero(p, cx, h, promised)
        || claim_outposts(p, cx)
        || wells(p, &cx.defs, cx.army.len())
        || upgrade_buildings(p, cx, h, promised)
    {
        return true;
    }
    let mut saving = false;
    unlock_production(p, cx, promised, &mut saving)
        || build_forge(p, cx)
        || research(p, cx, promised, saving)
}

/// Whether `costs` leave the goods promised to queued training and a wanted hall alone.
fn payable(f: &Frame, promised: &Bill, costs: &[Cost]) -> bool {
    costs.iter().all(|cost| {
        let held = promised
            .iter()
            .find(|(i, _)| *i == cost.item)
            .map_or(0, |(_, n)| *n);
        f.balance(cost.item.as_str()) >= cost.amount + held
    })
}

/// Recruits the next hero, or builds the academy it needs.
fn recruit_hero(p: &mut Planner, cx: &Colony, h: &Heroes, promised: &Bill) -> bool {
    let Heroes {
        recruit,
        trainer,
        academy,
        ..
    } = *h;
    let Colony { f, catalog, .. } = *cx;
    if let (Some(r), Some(t)) = (recruit, trainer) {
        let rd = catalog.get(r);
        if cx.admitted(rd)
            && f.can_afford(rd, promised)
            && p.emit(
                Action::Produce {
                    actor: t.id,
                    definition: rd.id.clone(),
                },
                format!("Recruit {} for the hero roster", rd.name),
            )
        {
            return true;
        }
    }
    if let Some(academy) = academy
        && p.build(
            academy,
            &format!(
                "Establish {} for hero recruitment",
                catalog.get(academy).name
            ),
            f.home,
        )
    {
        return true;
    }
    false
}

/// Claims an observed resource with the specialised outpost that stores it, found from
/// its placement and storage declarations.
fn claim_outposts(p: &mut Planner, cx: &Colony) -> bool {
    let Colony {
        f,
        catalog,
        ref buildings,
        ref defs,
        ..
    } = *cx;
    for &d in defs {
        let dd = catalog.get(d);
        let (Some(near), true) = (
            &dd.placement_near,
            dd.behaviors
                .storage
                .as_ref()
                .is_some_and(|s| s.dropoff == Some(true)),
        ) else {
            continue;
        };
        if buildings.iter().any(|b| b.def == d) {
            continue;
        }
        let source_def = cx.def_of(&near.source);
        let source = f.nearest_resource(f.home, |e| {
            !e.remembered
                && Some(e.def) == source_def
                && !f.hostiles.iter().any(|&h| dist(f.at(h).p, e.p) < 8.0)
                && f.geo.connected(f.home, e.p)
        });
        if let Some(source) = source {
            let s = f.at(source);
            let reason = format!("Claim observed {} with {}", f.def(s).name, dd.name);
            if p.build(d, &reason, s.p) {
                return true;
            }
        }
    }
    false
}

/// Upgrades a building when the upgrade opens something.
fn upgrade_buildings(p: &mut Planner, cx: &Colony, h: &Heroes, promised: &Bill) -> bool {
    let Colony { f, ref ready, .. } = *cx;
    for b in ready {
        let bd = f.def(b);
        let Some(upgrade) = &bd.upgrade else {
            continue;
        };
        if cx.useful_upgrade(h, bd)
            && f.own_entity(b).is_some_and(|e| e.upgrade.is_none())
            && payable(f, promised, &upgrade.items)
            && cx
                .get(&upgrade.target)
                .is_some_and(|t| f.available(t.requires.as_deref()))
        {
            let name = cx.get(&upgrade.target).map_or("", |t| t.name.as_str());
            if p.emit(
                Action::Upgrade { actor: b.id },
                format!("Advance to {name}"),
            ) {
                return true;
            }
        }
    }
    false
}

/// Builds advanced production that may be built. One the colony cannot pay for yet is
/// saved for instead of researching: research would spend the scarce good it waits on.
fn unlock_production(p: &mut Planner, cx: &Colony, promised: &Bill, saving: &mut bool) -> bool {
    let Colony {
        f,
        catalog,
        ref buildings,
        ref producers,
        ..
    } = *cx;
    for &d in producers {
        let dd = catalog.get(d);
        if dd.requires.as_ref().is_some_and(|r| !r.is_empty())
            && f.available(dd.requires.as_deref())
            && !buildings.iter().any(|b| b.def == d)
        {
            if p.build(
                d,
                &format!("Unlock advanced production at {}", dd.name),
                f.home,
            ) {
                return true;
            }
            *saving |= !f.can_afford(dd, promised);
        }
    }
    false
}

/// Builds the research building: one that only researches (halls and barracks research
/// too, but come by their own way), the first not yet standing that may be built.
fn build_forge(p: &mut Planner, cx: &Colony) -> bool {
    let Colony {
        f,
        catalog,
        ref buildings,
        ref defs,
        ..
    } = *cx;
    let forge = defs.iter().copied().find(|&d| {
        let dd = catalog.get(d);
        dd.behaviors.research.is_some()
            && dd.behaviors.production.is_none()
            && dd.behaviors.storage.is_none()
            && f.available(dd.requires.as_deref())
            && !buildings.iter().any(|b| b.def == d)
    });
    if let Some(forge) = forge
        && p.build(
            forge,
            &format!(
                "Establish {} for permanent improvements",
                catalog.get(forge).name
            ),
            f.home,
        )
    {
        return true;
    }
    false
}

/// Researches what helps the current force, one research at a time across the colony so
/// a race with many research buildings still spends on its army first.
fn research(p: &mut Planner, cx: &Colony, promised: &Bill, saving: bool) -> bool {
    let Colony {
        f,
        catalog,
        content,
        ref workers,
        ref army,
        ref buildings,
        ref ready,
        ref queues,
        ref worker_queues,
        income_need,
        ..
    } = *cx;
    let pending: Vec<&Id> = buildings
        .iter()
        .filter_map(|b| f.own_entity(b)?.research.as_ref())
        .flat_map(|r| r.queue.iter().map(|q| &q.id))
        .collect();
    // A building works on one thing at a time (D72): research at a building that
    // trains holds its training up. It researches there only with nothing queued to
    // train and nothing it trains wanted now that no other building could train.
    let army_plan = p.b.s.plan.army as usize;
    let holds_up = |b: &Known| -> bool {
        let Some(prod) = f
            .def(b)
            .behaviors
            .production
            .as_ref()
            .filter(|prod| prod.mode == ProductionMode::Queued)
        else {
            return false;
        };
        if !f.queue(b).is_empty() {
            return true;
        }
        prod.outputs.iter().any(|id| {
            let Some(o) = cx.get(id) else {
                return false;
            };
            let wanted = if o.behaviors.work.is_some() {
                ((workers.len() + worker_queues.len()) as u32) < income_need
            } else {
                f.recruits().any(|c| &c.definition == id) && army.len() + queues.len() < army_plan
            };
            wanted
                && !ready.iter().any(|other| {
                    other.id != b.id
                        && !f.researching(other)
                        && f.def(other)
                            .behaviors
                            .production
                            .as_ref()
                            .is_some_and(|op| op.outputs.contains(id))
                })
        })
    };
    // One research at a time across the colony, so a race with many research
    // buildings still spends on its army first.
    for b in ready.iter().filter(|_| pending.is_empty() && !saving) {
        let Some(queue) = f.own_entity(b).and_then(|e| e.research.as_ref()) else {
            continue;
        };
        if !queue.queue.is_empty() || holds_up(b) {
            continue;
        }
        let outputs = f
            .def(b)
            .behaviors
            .research
            .as_ref()
            .map_or(&[][..], |r| &r.outputs);
        let mut choices: Vec<(&Id, &canopy_content::game::Research)> = outputs
            .iter()
            .filter(|id| !f.researched.contains(id) && !pending.contains(id) && cx.open(id))
            .filter_map(|id| Some((id, content.rules.research.get(id.as_str())?)))
            .filter(|(_, r)| {
                f.available(r.requires.as_deref())
                    && payable(f, promised, &r.items)
                    && r.effects.iter().any(|e| {
                        f.own
                            .iter()
                            .any(|&u| e.units.contains(catalog.id(f.at(u).def)))
                    })
            })
            .collect();
        choices.sort_by(|a, b| b.1.priority.cmp(&a.1.priority).then(a.0.cmp(b.0)));
        if let Some((id, r)) = choices.first()
            && p.emit(
                Action::Research {
                    actor: b.id,
                    research: (*id).clone(),
                },
                format!("Research {} for the current force", r.name),
            )
        {
            return true;
        }
    }
    false
}

/// Keeps the goods of the next investment from cheap recruits, so a funded army leaves
/// room for it and the colony advances.
fn keep_for_investment(p: &mut Planner, cx: &Colony, h: &Heroes, reserve: &mut Bill) {
    let Heroes {
        recruit,
        trainer,
        academy,
        ..
    } = *h;
    let Colony {
        f,
        catalog,
        ref army,
        ref buildings,
        ref ready,
        ref defs,
        ref producers,
        ..
    } = *cx;
    let outpost = defs
        .iter()
        .copied()
        .find(|&d| {
            let dd = catalog.get(d);
            dd.placement_near.as_ref().is_some_and(|near| {
                dd.behaviors
                    .storage
                    .as_ref()
                    .is_some_and(|s| s.dropoff == Some(true))
                    && f.geo
                        .resources
                        .iter()
                        .any(|r| Some(r.definition) == cx.def_of(&near.source))
            }) && !buildings.iter().any(|b| b.def == d)
        })
        .or_else(|| next_well(f, &p.b.s.failed_sites, defs, army.len()).map(|(d, _)| d));
    let upgrade = ready.iter().find_map(|b| {
        let bd = f.def(b);
        let u = bd.upgrade.as_ref()?;
        (f.own_entity(b).is_some_and(|e| e.upgrade.is_none())
            && cx.useful_upgrade(h, bd)
            && cx
                .get(&u.target)
                .is_some_and(|t| f.available(t.requires.as_deref())))
        .then_some(u)
    });
    let next = outpost
        .or_else(|| {
            producers.iter().copied().find(|&d| {
                let dd = catalog.get(d);
                dd.requires.as_ref().is_some_and(|r| !r.is_empty())
                    && f.available(dd.requires.as_deref())
                    && !buildings.iter().any(|b| b.def == d)
            })
        })
        .or_else(|| {
            defs.iter().copied().find(|&d| {
                catalog.get(d).behaviors.research.is_some() && !buildings.iter().any(|b| b.def == d)
            })
        });
    let first = if trainer.is_some() {
        recruit.and_then(|r| catalog.get(r).creation.as_ref().map(|c| c.items()))
    } else {
        academy.and_then(|a| catalog.get(a).creation.as_ref().map(|c| c.items()))
    };
    let investment = first
        .or_else(|| outpost.and_then(|o| catalog.get(o).creation.as_ref().map(|c| c.items())))
        .or_else(|| upgrade.map(|u| u.items.as_slice()))
        .or_else(|| next.and_then(|n| catalog.get(n).creation.as_ref().map(|c| c.items())))
        .unwrap_or(&[]);
    for c in investment {
        add_max(reserve, &c.item, c.amount);
    }
}

/// A tower that crews itself (`garrison.crew`) guards the workers: one once the army
/// stands, more while raiders come to the base.
fn raise_tower(p: &mut Planner, cx: &Colony, promised: &Bill) -> bool {
    let Colony {
        f,
        catalog,
        ref army,
        ref buildings,
        ref defs,
        ..
    } = *cx;
    let tower = defs.iter().copied().find(|&d| {
        let dd = catalog.get(d);
        dd.garrison.as_ref().is_some_and(|g| g.crew.is_some())
            && f.available(dd.requires.as_deref())
    });
    if let Some(tower) = tower {
        let standing = buildings
            .iter()
            .filter(|b| f.def(b).garrison.as_ref().is_some_and(|g| g.crew.is_some()))
            .count();
        let raided = f
            .hostiles
            .iter()
            .map(|&i| f.at(i))
            .any(|e| e.unit && f.def(e).behaviors.combat.is_some() && dist(e.p, f.home) < 40.0);
        let wanted = if raided { 3 } else { 1 };
        let mine = f.nearest_resource(f.home, |r| {
            !r.remembered && f.def(r).kind == Kind::Building && dist(r.p, f.home) < 40.0
        });
        let origin = mine.map_or(f.home, |m| {
            let m = f.at(m).p;
            Pt::new((m.x + f.home.x) / 2.0, (m.y + f.home.y) / 2.0)
        });
        if army.len() >= 3
            && standing < wanted
            && f.can_afford(catalog.get(tower), promised)
            && p.build(tower, "Raise a tower over the workers", origin)
        {
            return true;
        }
    }
    false
}

/// Trains the composition's recruit it lacks most for the enemies seen, or saves for it.
/// Army production is independent of the worker pool.
fn train_army(p: &mut Planner, cx: &Colony, reserve: &mut Bill) -> bool {
    let Colony {
        f,
        catalog,
        rules,
        content,
        ref army,
        ref barracks,
        ref queues,
        ..
    } = *cx;
    if (army.len() + queues.len()) >= p.b.s.plan.army as usize {
        return false;
    }
    let a = &rules.army;
    let enemies: Vec<&Known> = f
        .hostiles
        .iter()
        .map(|&i| f.at(i))
        .filter(|e| e.unit && f.def(e).behaviors.combat.is_some())
        .collect();
    let matchup = |d: &Definition| -> f64 {
        let c = d.behaviors.combat.as_ref().expect("combat");
        if enemies.is_empty() {
            return 1.0;
        }
        let n = enemies.len() as f64;
        let ranged = enemies
            .iter()
            .filter(|e| {
                f.def(e)
                    .behaviors
                    .combat
                    .as_ref()
                    .is_some_and(|c| c.range > 1.5)
            })
            .count() as f64
            / n;
        let multipliers = content.rules.damage_multipliers.get(&c.damage_type);
        let armor = enemies
            .iter()
            .map(|e| {
                let armor = f.def(e).body.as_ref().map(|b| &b.armor_type);
                f64::from(
                    armor
                        .and_then(|a| multipliers.and_then(|m| m.get(a)))
                        .copied()
                        .unwrap_or(1000),
                )
            })
            .sum::<f64>()
            / n
            / 1000.0;
        let shaped = armor
            * if c.range > 1.5 {
                1.2 - ranged * 0.3
            } else {
                1.0 + ranged * 0.3
            };
        shaped.clamp(0.65, 1.4)
    };
    let count = |d: Def| {
        army.iter().filter(|e| e.def == d).count() + queues.iter().filter(|&&q| q == d).count()
    };
    let mut choices: Vec<(Def, f64)> = f
        .recruits()
        .filter_map(|c| {
            let d = cx.def_of(&c.definition)?;
            let value = (count(d) as f64 + 1.0) / (f64::from(c.weight) * matchup(catalog.get(d)));
            Some((d, value))
        })
        .collect();
    choices.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    for (d, _) in choices {
        let dd = catalog.get(d);
        if dd.max_owned.is_some_and(|m| count(d) as u32 >= m) {
            continue;
        }
        let producer = barracks.iter().find(|b| {
            f.def(b)
                .behaviors
                .production
                .as_ref()
                .is_some_and(|prod| prod.outputs.contains(&dd.id))
                && f.queue(b).len() < 2
                && !f.researching(b)
        });
        // Saving is worth it only when every good is at least half there: waiting on
        // a scarce good (substance far out) while the plentiful one piles up starves
        // the army.
        let near = items(dd).iter().all(|c| {
            let held = reserve
                .iter()
                .find(|(i, _)| *i == c.item)
                .map_or(0, |(_, n)| *n);
            2 * i64::from(f.balance(c.item.as_str())) >= i64::from(c.amount) + 2 * i64::from(held)
        });
        if producer.is_some()
            && f.available(dd.requires.as_deref())
            && army.len() as u32 >= a.minimum
            && !f.can_afford(dd, reserve)
            && near
            && items(dd)
                .iter()
                .all(|c| f.balance(c.item.as_str()) >= c.amount || f.accepts(c.item.as_str()))
        {
            // Save for the composition's next recruit instead of spending every
            // delivery on an affordable fallback; below the army floor, replacements
            // come first.
            for c in items(dd) {
                add_max(reserve, &c.item, c.amount);
            }
            break;
        }
        if let Some(producer) = producer
            && cx.admitted(dd)
            && f.can_afford(dd, reserve)
            && p.emit(
                Action::Produce {
                    actor: producer.id,
                    definition: dd.id.clone(),
                },
                format!("Train {} within colony supply", dd.name),
            )
        {
            return true;
        }
    }
    false
}

/// Builds a sanctuary for hero recovery before the next fight.
fn prepare_sanctuary(p: &mut Planner, cx: &Colony, reserve: &Bill) -> bool {
    let Colony {
        f,
        catalog,
        ref army,
        ref buildings,
        sanctuary,
        ..
    } = *cx;
    if let Some(sanctuary) = sanctuary
        && army.len() >= 5
        && !buildings.iter().any(|b| b.def == sanctuary)
        && f.can_afford(catalog.get(sanctuary), reserve)
        && p.build(
            sanctuary,
            "Prepare hero recovery before the next fight",
            f.home,
        )
    {
        return true;
    }
    false
}

/// Plants a forest when timber near home runs low.
fn replenish_timber(p: &mut Planner, cx: &Colony, reserve: &Bill) -> bool {
    let Colony {
        f,
        catalog,
        ref workers,
        ref buildings,
        forest,
        w,
        ..
    } = *cx;
    let nearby_trees = f
        .resources
        .iter()
        .map(|&i| f.at(i))
        .filter(|e| {
            matches!(f.def(e).creation, Some(Creation::Plant { .. })) && dist(e.p, f.home) < 32.0
        })
        .count();
    if let Some(forest) = forest
        && workers.len() as u32 >= w.target
        && nearby_trees < 18
        && !buildings.iter().any(|b| b.def == forest)
        && f.can_afford(catalog.get(forest), reserve)
        && p.build(forest, "Replenish accessible timber", f.home)
    {
        return true;
    }
    false
}

/// Adds a producer once the existing ones are saturated, sooner when goods pile up faster
/// than slow, costly training spends them.
fn add_throughput(p: &mut Planner, cx: &Colony, promised: &Bill) -> bool {
    let Colony {
        f,
        catalog,
        rules,
        ref army,
        ref barracks,
        ref producers,
        ..
    } = *cx;
    let banked = |d: Def| {
        items(catalog.get(d))
            .iter()
            .all(|c| f.balance(c.item.as_str()) >= 3 * c.amount.max(100))
    };
    // The recruits a producer could train from the goods piled up (three of each).
    let piled_outputs = |d: Def| {
        catalog
            .get(d)
            .behaviors
            .production
            .as_ref()
            .map_or(0, |prod| {
                prod.outputs
                    .iter()
                    .filter_map(|id| cx.get(id))
                    .filter(|o| {
                        f.available(o.requires.as_deref())
                            && items(o)
                                .iter()
                                .all(|c| f.balance(c.item.as_str()) >= 3 * c.amount)
                    })
                    .count()
            })
    };
    // A researching barracks trains nothing until it is done (D72).
    let saturated = barracks
        .iter()
        .all(|b| f.queue(b).len() >= 2 || f.researching(b));
    if let Some(d) = producers
        .iter()
        .copied()
        .filter(|&d| {
            f.can_afford(catalog.get(d), promised)
                && ((saturated
                    && barracks.len()
                        < 3.min(1 + army.len() / rules.army_per_producer.max(1) as usize))
                    || (barracks.len() < MAX_PRODUCERS && banked(d) && piled_outputs(d) > 0))
        })
        .max_by_key(|&d| (piled_outputs(d), std::cmp::Reverse(d)))
        && p.build(d, "Add production throughput to match income", f.home)
    {
        return true;
    }
    false
}

/// Worker assignments: release builders, replace exhausted sources, staff the most
/// needed goods, and scout for resources when none are known near home.
fn harvesting(p: &mut Planner, workers: &[&Known]) {
    let f = p.b.f;
    let catalog = f.catalog();
    let rules = f.rules;
    let tick = f.tick;
    let def_of = |id: &Id| f.find(id.as_str());
    let get = |id: &Id| def_of(id).map(|d| catalog.get(d));
    let free: Vec<&Known> = workers.iter().copied().filter(|w| f.free(w)).collect();
    let reserve = (rules.workers_at(f.tick).reserve as usize).min(workers.len().saturating_sub(2));
    let gathering_target = |w: &Known| match f.order(w) {
        Some(Order::Gather { target }) => Some(target.0),
        _ => None,
    };
    let manual: Vec<&Known> = workers
        .iter()
        .copied()
        .filter(|w| {
            gathering_target(w).is_some()
                && f.own_unit(w).is_some_and(|u| u.work.employment.is_none())
        })
        .collect();
    let pending_move = |w: &Known| f.own_unit(w).is_some_and(|u| u.work.pending_move.is_some());
    if free.len() < reserve
        && workers.len() as u32 > rules.workers_at(f.tick).minimum
        && let Some(release) = manual
            .iter()
            .filter(|w| f.cargo(w).is_none() && !pending_move(w))
            .max_by_key(|w| w.id)
        && p.emit(
            Action::Stop {
                actors: vec![release.id],
            },
            "Release one worker for construction",
        )
    {
        return;
    }
    let spare: Vec<&Known> = free.iter().skip(reserve).copied().collect();
    let harvests_of = |w: &Known| -> &[Id] {
        f.def(w)
            .behaviors
            .work
            .as_ref()
            .and_then(|work| work.harvests.as_deref())
            .unwrap_or(&[])
    };
    let workforce = gathering(f);
    let has_room =
        |r: &Known| workforce(r).is_none_or(|(workers, recommended)| workers < recommended);
    let hostile_near = |r: &Known, d: f64| f.hostiles.iter().any(|&h| dist(f.at(h).p, r.p) < d);
    // Gathering needs the resource in sight; the old AI also chose remembered ones, which
    // the simulation refuses, wasting the decision (docs/decisions.md D27).
    let orderable = |r: &Known| !r.remembered;
    for w in workers {
        let Some(target) = gathering_target(w) else {
            continue;
        };
        if f.job(w).is_some() || f.cargo(w).is_some() || pending_move(w) {
            continue;
        }
        if f.get(target)
            .and_then(|r| r.resource)
            .is_some_and(|r| r.amount > 0)
        {
            continue;
        }
        let harvests = harvests_of(w);
        let replacement = f.nearest_resource(w.p, |r| {
            harvests.iter().any(|id| {
                get(id)
                    .and_then(harvest_source)
                    .is_some_and(|s| Some(catalog.family(r.def)) == def_of(s))
                    && f.accepts(id.as_str())
            }) && orderable(r)
                && has_room(r)
                && f.open(r)
                && f.geo.connected(w.p, r.p)
                && !hostile_near(r, 6.0)
        });
        if let Some(r) = replacement
            && p.emit(
                Action::Gather {
                    actors: vec![w.id],
                    target: f.at(r).id,
                    append: None,
                },
                "Move an exhausted harvesting assignment to an observed resource",
            )
        {
            return;
        }
        if p.emit(
            Action::Stop { actors: vec![w.id] },
            "Release a harvesting assignment with no known source",
        ) {
            return;
        }
    }
    let mut harvests: Vec<&Id> = Vec::new();
    for w in workers {
        for id in harvests_of(w) {
            if !harvests.contains(&id) {
                harvests.push(id);
            }
        }
    }
    let source_of_target = |w: &Known| {
        gathering_target(w)
            .and_then(|t| f.get(t))
            .map(|r| catalog.family(r.def))
    };
    let demand = |id: &Id| -> f64 {
        let source = get(id).and_then(harvest_source).and_then(&def_of);
        let count = workers
            .iter()
            .filter(|w| {
                f.job(w).and_then(|j| j.item.as_ref()) == Some(id)
                    || (source.is_some() && source_of_target(w) == source)
            })
            .count();
        (count as f64 + 1.0) * (1.0 + f64::from(f.balance(id.as_str())) / 100.0)
    };
    harvests.sort_by(|a, b| demand(a).total_cmp(&demand(b)).then(a.cmp(b)));
    for &item in &harvests {
        let Some(source) = get(item).and_then(harvest_source).and_then(&def_of) else {
            continue;
        };
        if !f.accepts(item.as_str()) {
            continue;
        }
        let mut worker = spare
            .iter()
            .copied()
            .find(|w| harvests_of(w).contains(item));
        // New outposts must be staffed even when every worker has a job: move one
        // empty-handed gatherer from a much better staffed source, keeping at least two
        // there. Hysteresis and a review interval prevent oscillation.
        let mut rebalanced = false;
        if worker.is_none()
            && p.b
                .s
                .inspected
                .get("economy:rebalance")
                .is_none_or(|&t| t <= tick)
        {
            let donor = harvests.iter().rev().copied().find(|&other| {
                if other == item || demand(other) <= demand(item) * 2.0 {
                    return false;
                }
                let Some(s) = get(other).and_then(harvest_source).and_then(&def_of) else {
                    return false;
                };
                manual
                    .iter()
                    .filter(|w| source_of_target(w) == Some(s))
                    .count()
                    > 2
            });
            if let Some(donor_source) = donor
                .and_then(&get)
                .and_then(harvest_source)
                .and_then(&def_of)
            {
                worker = manual.iter().copied().find(|w| {
                    f.cargo(w).is_none()
                        && !pending_move(w)
                        && harvests_of(w).contains(item)
                        && source_of_target(w) == Some(donor_source)
                });
                rebalanced = worker.is_some();
            }
        }
        let Some(worker) = worker else {
            continue;
        };
        let target = f.nearest_resource(f.home, |r| {
            catalog.family(r.def) == source
                && orderable(r)
                && has_room(r)
                && f.open(r)
                && f.geo.connected(f.home, r.p)
                && !hostile_near(r, 6.0)
        });
        if let Some(target) = target {
            let reason = if rebalanced {
                format!("Rebalance an empty-handed gatherer to {item}")
            } else {
                format!("Assign an available worker to {item}")
            };
            if p.emit(
                Action::Gather {
                    actors: vec![worker.id],
                    target: f.at(target).id,
                    append: None,
                },
                reason,
            ) {
                if rebalanced {
                    p.b.s
                        .inspected
                        .insert("economy:rebalance".into(), tick + 200);
                }
                return;
            }
        }
    }
    // On depletion, scout an authored resource site rather than knowing its amount in fog.
    if let Some(&first) = spare.first()
        && !f.resources.iter().any(|&i| dist(f.at(i).p, f.home) < 40.0)
    {
        let mut sites: Vec<&super::geography::ResourceSite> = f
            .geo
            .resources
            .iter()
            .filter(|r| {
                dist(r.point, f.home) < 80.0
                    && !f.visible(r.point)
                    && f.geo.connected(f.home, r.point)
            })
            .collect();
        sites.sort_by(|a, b| dist(a.point, f.home).total_cmp(&dist(b.point, f.home)));
        if let Some(site) = sites.first() {
            let index = f.index_of(first.id).expect("known");
            let destination = f.nearest_safe(site.point, &[index]);
            p.emit(
                Action::Move {
                    actors: vec![first.id],
                    destination: f.geo.cell_point(destination),
                    attack_move: None,
                    append: None,
                },
                "Inspect the next known resource site",
            );
        }
    }
}

/// Workers assigned to each seen harvest building against its recommendation (the
/// public `gathering` of a view). The old observation boundary dropped it for neutral
/// deposits, so the AI never respected the recommendation (docs/decisions.md D27).
fn gathering<'a>(f: &'a super::frame::Frame) -> impl Fn(&Known) -> Option<(u32, u32)> + 'a {
    let state = f.input.state;
    let catalog = f.catalog();
    let mut sites: BTreeMap<u32, u32> = BTreeMap::new();
    for &id in &f.input.economy().index.units {
        let Some(e) = state.entities.get(id) else {
            continue;
        };
        if e.hp == Some(0) {
            continue;
        }
        let Some(u) = e.unit.as_ref() else {
            continue;
        };
        let job = u
            .work
            .job
            .and_then(|j| state.economy.job(j))
            .filter(|j| j.kind == crate::economy::JobKind::Harvest)
            .and_then(|j| j.source);
        let order = match &u.order {
            Some(Order::Gather { target }) => Some(*target),
            _ => None,
        };
        if let Some(source) = job.or(order) {
            *sites.entry(source.0).or_default() += 1;
        }
    }
    move |r: &Known| {
        let d = catalog.get(r.def);
        if r.remembered || d.kind != Kind::Building {
            return None;
        }
        let h = d.harvesting.as_ref()?;
        Some((
            sites.get(&r.id).copied().unwrap_or(0),
            h.recommended_workers,
        ))
    }
}
