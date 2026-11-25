//! Attack approach (D101): how a unit gets to where its weapon reaches its target. Melee
//! units fill a ring round a unit they attack (`ring`); ranged ones walk at it and stop in
//! reach (`direct`, StarCraft II's); buildings, and the lab's old mode, keep the old game's
//! spot search (`attackApproach.ts`, `attackPositions.ts`: a free cell from which the
//! weapon reaches, nearest first, cells an ally already heads to costing four cells more,
//! preferring a straight clear approach, else one of the first eight valid cells). Range
//! is measured between body edges, a building's from its footprint (as StarCraft II,
//! Warcraft III and Dota measure it), so a melee attacker walks in from the cell beside a
//! wall to stand against it ([`stand`]). Whether a target can be got at at all over the
//! terrain is [`reachable`].

use super::senses::{Senses, half_extents};
use crate::{
    entity::EntityId,
    spatial::{Fixed, Spatial, Spot},
    state::State,
};

/// How far ahead (seconds of its travel) a chaser aims at a target on the move.
const LEAD_SECONDS: f64 = 0.75;
/// Detour destinations remembered while looking for a direct approach.
const DETOURS: usize = 8;
/// Penalty in cells for a cell an ally already heads to.
const RESERVED_PENALTY: f64 = 2.0;
/// How far off a building's wall the nearest cell centre a body fits on can leave it
/// (cells): footprints end on cell edges, so centres stand half and whole cells past them.
/// A melee attacker walks in from there to strike.
const CLOSE_IN: f64 = 1.0;

struct Candidate {
    score: f64,
    spot: Spot,
    index: usize,
}

impl Candidate {
    /// The order candidates are tried in: score, row, column, then generation order, so
    /// no two compare equal.
    fn order(&self, other: &Self) -> std::cmp::Ordering {
        self.score
            .total_cmp(&other.score)
            .then(self.spot.y.cmp(&other.spot.y))
            .then(self.spot.x.cmp(&other.spot.x))
            .then(self.index.cmp(&other.index))
    }
}

/// A candidate in a heap that pops the first one to try.
struct Next(Candidate);

impl PartialEq for Next {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Next {}
impl PartialOrd for Next {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Next {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.order(&self.0)
    }
}

/// Squared gap in cells between `actor`'s body standing at `(x, y)` and `target` (old
/// `bodyRange` from a point).
fn body_range_from(
    spatial: &Spatial,
    actor: &crate::entity::Entity,
    target: &crate::entity::Entity,
    x: f64,
    y: f64,
) -> f64 {
    let reach = spatial.body_of(actor).radius
        + if target.unit.is_some() {
            spatial.body_of(target).radius
        } else {
            0.0
        };
    let gap = (spatial.point_range(x, y, target).sqrt() - reach).max(0.0);
    gap * gap
}

/// Whether a route's goal no longer serves the attack: taken, out of reach, or blocked
/// for the weapon.
pub fn stale_goal(
    senses: &Senses,
    spatial: &Spatial,
    state: &State,
    actor: EntityId,
    target: EntityId,
    goal: Spot,
) -> bool {
    let (e, t) = (
        state.entities.get(actor).expect("actor"),
        state.entities.get(target).expect("target"),
    );
    let weapon = senses.weapon(e).expect("weapon");
    let body = spatial.body_of(e);
    let (x, y) = (f64::from(goal.x), f64::from(goal.y));
    if spatial.tuning.approach == crate::movement::tuning::Approach::Ring
        && t.unit.is_some()
        && !weapon.ranged()
    {
        // A ring spot (D101) lasts while it stays on the ring round the target and no ally
        // fights from it; the soft crowd on the way does not make it stale.
        let distance = ring_aim(spatial.body_of(t).radius, body.radius);
        let (tx, ty) = (
            f64::from(t.position.x) / 1000.0,
            f64::from(t.position.y) / 1000.0,
        );
        let off = (((x - tx) * (x - tx) + (y - ty) * (y - ty)).sqrt() - distance).abs() > 0.5;
        let spacing = 2.0 * body.radius * spatial.tuning.ring_spacing as f64 / 100.0;
        let fought = state.entities.iter().any(|o| {
            o.id != actor
                && o.owner == e.owner
                && o.unit
                    .as_ref()
                    .is_some_and(|u| u.target == Some(target) && u.combat.attack.is_some())
                && {
                    let (ox, oy) = (
                        f64::from(o.position.x) / 1000.0 - x,
                        f64::from(o.position.y) / 1000.0 - y,
                    );
                    (ox * ox + oy * oy).sqrt() < spacing * 0.5
                }
        });
        return off || fought;
    }
    !spatial.free(goal, Some(actor), Some(&body), None)
        || stand(senses, spatial, state, e, t, &weapon, goal).is_none()
}

/// Routes `actor` to where it can hit `target`, as the tuning's approach says (D101).
pub fn route_to_attack(
    senses: &Senses,
    spatial: &mut Spatial,
    state: &mut State,
    actor: EntityId,
    target: EntityId,
) -> bool {
    let _span = tracing::trace_span!("attack approach").entered();
    use crate::movement::tuning::Approach;
    let (e, t) = (
        state.entities.get(actor).expect("actor"),
        state.entities.get(target).expect("target"),
    );
    let ranged = senses.weapon(e).is_some_and(|w| w.ranged());
    // Rings are round units; buildings keep the spot search.
    let round = t.unit.is_some();
    // A unit on the move is chased straight at until the attacker is close: a spot or a
    // ring place by where it stood is stale before it is reached, and walking to one after
    // another trails it at its own pace, never in reach.
    if round && running_from(senses, spatial, e, t) {
        return direct(spatial, state, actor, target)
            || route_to_spot(senses, spatial, state, actor, target);
    }
    match spatial.tuning.approach {
        Approach::Spots => route_to_spot(senses, spatial, state, actor, target),
        Approach::Ring if round && !ranged => {
            ring(senses, spatial, state, actor, target)
                || route_to_spot(senses, spatial, state, actor, target)
        }
        Approach::Direct | Approach::Ring if round => {
            direct(spatial, state, actor, target)
                || route_to_spot(senses, spatial, state, actor, target)
        }
        _ => route_to_spot(senses, spatial, state, actor, target),
    }
}

/// Whether `t` is walking away from `e` (its next waypoint lies further from `e`'s side)
/// and `e` cannot hit it yet: chased straight at, aimed ahead of, rather than at a spot or
/// a ring place. A unit coming at `e` is met where it stands.
fn running_from(
    senses: &Senses,
    spatial: &Spatial,
    e: &crate::entity::Entity,
    t: &crate::entity::Entity,
) -> bool {
    let Some(weapon) = senses.weapon(e) else {
        return false;
    };
    let Some(&next) = t.unit.as_ref().and_then(|u| u.route.first()) else {
        return false;
    };
    let p = spatial.point(next);
    let (ax, ay) = (
        f64::from(t.position.x - e.position.x),
        f64::from(t.position.y - e.position.y),
    );
    let (mx, my) = (f64::from(p.x - t.position.x), f64::from(p.y - t.position.y));
    ax * mx + ay * my > 0.0 && spatial.body_range(e, t) > weapon.range * weapon.range
}

/// StarCraft II's approach: walk at the target; the unit stops once in reach. A target on
/// the move is aimed ahead of, where it will be in a moment: the way there runs straight
/// through it, so the chaser closes at its full speed (the cell it stands on is taken, and
/// one beside or behind it would send the chaser off at an angle).
fn direct(spatial: &mut Spatial, state: &mut State, actor: EntityId, target: EntityId) -> bool {
    let Some(t) = state.entities.get(target) else {
        return false;
    };
    let deck = spatial.deck_of(t);
    let (x, y) = ahead(spatial, t, LEAD_SECONDS);
    let spot = Spot::new(x.round() as i32, y.round() as i32, deck);
    let e = state.entities.get_mut(actor).expect("actor");
    spatial.route(e, spot, false)
}

/// How far from a target of radius `tr` a ring goal stands for an attacker of radius
/// `ar`: half the attacker's body inside touching.
fn ring_aim(tr: f64, ar: f64) -> f64 {
    tr + ar * 0.5
}

/// The angle `a` brought into (-π, π].
fn wrap(a: f64) -> f64 {
    let tau = std::f64::consts::TAU;
    let mut a = a % tau;
    if a > std::f64::consts::PI {
        a -= tau;
    } else if a <= -std::f64::consts::PI {
        a += tau;
    }
    a
}

/// Where a unit on the move will be in `seconds`, cells: along its route at its speed.
fn ahead(spatial: &Spatial, e: &crate::entity::Entity, seconds: f64) -> (f64, f64) {
    let here = (
        f64::from(e.position.x) / 1000.0,
        f64::from(e.position.y) / 1000.0,
    );
    let Some(&next) = e.unit.as_ref().and_then(|u| u.route.first()) else {
        return here;
    };
    let speed = spatial
        .profiles
        .get(e.definition)
        .motion
        .map_or(0.0, |m| m.speed);
    let p = spatial.point(next);
    let (dx, dy) = (
        f64::from(p.x) / 1000.0 - here.0,
        f64::from(p.y) / 1000.0 - here.1,
    );
    let l = (dx * dx + dy * dy).sqrt();
    if l < 1e-6 {
        return here;
    }
    let go = (speed * seconds).min(l * 4.0);
    (here.0 + dx / l * go, here.1 + dy / l * go)
}

/// Ring fill (D101): the melee attackers of one target share the ring round it. The ring
/// holds as many as fit; those nearest the target take it, each the spot on its own side
/// in the group's order round the target (so nobody crosses), the group's spots a block
/// centred on where it comes from; those bound past the target's flank walk round it; the
/// rest wait a row further out. With the lab's `lead_fleeing`, a faster group aims where a
/// fleeing target is going and closes in front of it.
fn ring(
    senses: &Senses,
    spatial: &mut Spatial,
    state: &mut State,
    actor: EntityId,
    target: EntityId,
) -> bool {
    use crate::math::{atan2, cos, sin};
    let (e, t) = (
        state.entities.get(actor).expect("actor"),
        state.entities.get(target).expect("target"),
    );
    let Some(weapon) = senses.weapon(e) else {
        return false;
    };
    let body = spatial.body_of(e);
    let tr = spatial.body_of(t).radius;
    let ar = body.radius;
    // Where the ring stands (bodies touching), and the goals: half a body inside it, so a
    // unit walks in from its spot's side until the target's body stops it, in reach
    // whatever cell the goal rounds to.
    let distance = tr + ar;
    let aim = ring_aim(tr, ar);
    let spacing = (2.0 * ar * spatial.tuning.ring_spacing as f64 / 100.0).max(0.25);
    let slots = ((std::f64::consts::TAU * distance / spacing).floor() as usize).max(1);
    let mut centre = (
        f64::from(t.position.x) / 1000.0,
        f64::from(t.position.y) / 1000.0,
    );
    let here = (
        f64::from(e.position.x) / 1000.0,
        f64::from(e.position.y) / 1000.0,
    );
    if spatial.tuning.lead_fleeing && t.unit.as_ref().is_some_and(|u| !u.route.is_empty()) {
        let speed = |x: &crate::entity::Entity| {
            spatial
                .profiles
                .get(x.definition)
                .motion
                .map_or(0.0, |m| m.speed)
        };
        let (mine, theirs) = (speed(e), speed(t));
        let gap = ((here.0 - centre.0) * (here.0 - centre.0)
            + (here.1 - centre.1) * (here.1 - centre.1))
            .sqrt();
        if mine > theirs * 1.1 {
            let seconds = (gap / (mine - theirs)).min(3.0);
            centre = ahead(spatial, t, seconds);
        }
    }
    // The target's melee attackers of the actor's owner and layer, the actor among them.
    let tick = state.tick;
    let mut attackers: Vec<(f64, EntityId, f64, Option<f64>)> = state
        .entities
        .iter()
        .filter(|o| {
            (o.id == actor
                || (o.owner == e.owner
                    && o.active(tick)
                    && o.unit.as_ref().is_some_and(|u| u.target == Some(target))))
                && spatial.body_of(o).air == body.air
                && senses.weapon(o).is_some_and(|w| !w.ranged())
        })
        .map(|o| {
            let (x, y) = (
                f64::from(o.position.x) / 1000.0,
                f64::from(o.position.y) / 1000.0,
            );
            let (dx, dy) = (x - centre.0, y - centre.1);
            // A spot it already heads to on this ring (its goal at the ring's distance).
            let claim = o
                .unit
                .as_ref()
                .filter(|u| !u.route.is_empty())
                .and_then(|u| u.goal)
                .and_then(|g| {
                    let p = spatial.point(g);
                    let (gx, gy) = (
                        f64::from(p.x) / 1000.0 - centre.0,
                        f64::from(p.y) / 1000.0 - centre.1,
                    );
                    ((gx * gx + gy * gy).sqrt() - aim)
                        .abs()
                        .le(&1.0)
                        .then(|| atan2(gy, gx))
                });
            ((dx * dx + dy * dy).sqrt(), o.id, atan2(dy, dx), claim)
        })
        .collect();
    // Spots stand at fixed angles round the target, so the ring never turns under the
    // attackers. One already in reach keeps the spot it stands at; the rest, nearest first,
    // each take the free spot closest to the side they come from (so nobody crosses
    // another's way more than it must); beyond what the ring holds, a row further out.
    attackers.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let step = std::f64::consts::TAU / slots as f64;
    let slot_of = |bearing: f64| {
        (((bearing + std::f64::consts::TAU) % std::f64::consts::TAU / step).round() as usize)
            % slots
    };
    let reach = distance + weapon.range + 0.125;
    let mut taken = vec![false; slots];
    let mut placed: Option<usize> = None;
    let mut queued: Vec<&(f64, EntityId, f64, Option<f64>)> = Vec::new();
    for a in &attackers {
        if a.0 <= reach && !taken[slot_of(a.2)] {
            taken[slot_of(a.2)] = true;
            if a.1 == actor {
                placed = Some(slot_of(a.2));
            }
        } else {
            queued.push(a);
        }
    }
    // Those on their way keep the spot they head to while it is free: a spot is changed
    // only when someone took it first, so nobody turns back and forth.
    let mut unclaimed = Vec::new();
    for a in queued {
        match a.3.map(slot_of) {
            Some(k) if !taken[k] => {
                taken[k] = true;
                if a.1 == actor {
                    placed = Some(k);
                }
            }
            _ => unclaimed.push(a),
        }
    }
    let queued = unclaimed;
    let own_bearing = attackers.iter().find(|a| a.1 == actor).map_or(0.0, |a| a.2);
    if placed.is_none() {
        for a in queued {
            let best = (0..slots).filter(|&k| !taken[k]).min_by(|&x, &y| {
                let gap = |k: usize| wrap(k as f64 * step - a.2).abs();
                gap(x).total_cmp(&gap(y)).then(x.cmp(&y))
            });
            let Some(k) = best else {
                break;
            };
            taken[k] = true;
            if a.1 == actor {
                placed = Some(k);
                break;
            }
        }
    }
    let (angle, radius) = match placed {
        Some(k) => (k as f64 * step, aim),
        // A row further out, on its own side: it steps in when a spot frees.
        None => (own_bearing, distance + 2.0 * ar + 0.25),
    };
    let point = (
        centre.0 + radius * cos(angle),
        centre.1 + radius * sin(angle),
    );
    let deck = spatial.deck_of(t);
    let spot = |p: (f64, f64)| Spot::new(p.0.round() as i32, p.1.round() as i32, deck);
    let goal = spot(point);
    if !spatial.unit_walkable(goal, &body) {
        return false;
    }
    // Round the flank when the spot is well round the target from the unit: along an arc
    // outside the ring, an eighth of a turn a waypoint.
    let mut waypoints = Vec::new();
    let turn = wrap(angle - own_bearing);
    let gap = ((here.0 - centre.0) * (here.0 - centre.0)
        + (here.1 - centre.1) * (here.1 - centre.1))
        .sqrt();
    if turn.abs() > std::f64::consts::FRAC_PI_3 && gap < distance * 4.0 + 4.0 {
        let outer = distance + 2.0 * ar + 0.5;
        let steps = (turn.abs() / std::f64::consts::FRAC_PI_4).ceil() as usize;
        for k in 1..steps {
            let a = own_bearing + turn * k as f64 / steps as f64;
            waypoints.push(spot((centre.0 + outer * cos(a), centre.1 + outer * sin(a))));
        }
    }
    waypoints.push(goal);
    let from = crate::spatial::Fixed::on(e.position.x, e.position.y, spatial.deck_of(e));
    let mut previous = from;
    let mut nodes = Vec::new();
    for w in &waypoints {
        let p = w.fixed();
        let Some(node) = spatial.node(*w) else {
            nodes.clear();
            break;
        };
        if !spatial.clear_segment(previous, p, None, &body) {
            nodes.clear();
            break;
        }
        nodes.push(node);
        previous = p;
    }
    let e = state.entities.get_mut(actor).expect("actor");
    if nodes.is_empty() {
        return spatial.route(e, goal, false);
    }
    let u = e.unit.as_mut().expect("unit");
    u.goal = nodes.last().copied();
    u.route = nodes;
    u.segment = None;
    true
}

/// The cells round a target an attacker might strike it from: a box about its footprint
/// (or its body), each cell within `range` of it: the weapon's range past both bodies, or
/// past a building's wall at least the cells beside it ([`CLOSE_IN`]), walked in from.
struct Window {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    centre: (f64, f64),
    half: (f64, f64),
    range: f64,
}

impl Window {
    fn new(
        senses: &Senses,
        spatial: &Spatial,
        e: &crate::entity::Entity,
        t: &crate::entity::Entity,
        weapon: &super::rules::Weapon,
    ) -> Self {
        let range = spatial.body_of(e).radius
            + if t.unit.is_some() {
                weapon.range + spatial.body_of(t).radius
            } else {
                weapon.range.max(CLOSE_IN)
            };
        let centre = (
            f64::from(t.position.x) / 1000.0,
            f64::from(t.position.y) / 1000.0,
        );
        let (hx, hy) = half_extents(senses.catalog, t);
        let size = spatial.size() as i64;
        Self {
            x0: ((centre.0 - hx - range).ceil() as i64).max(0),
            y0: ((centre.1 - hy - range).ceil() as i64).max(0),
            x1: ((centre.0 + hx + range).floor() as i64).min(size - 1),
            y1: ((centre.1 + hy + range).floor() as i64).min(size - 1),
            centre,
            half: (hx, hy),
            range,
        }
    }

    /// Calls `visit` with every spot of the window's cells within its range, row by row
    /// (each floor of a cell on maps with decks), until it returns false.
    fn spots(&self, spatial: &Spatial, mut visit: impl FnMut(Spot) -> bool) {
        let surfaces = spatial.terrain().surfaces();
        for y in self.y0..=self.y1 {
            for x in self.x0..=self.x1 {
                let dx = ((x as f64 - self.centre.0).abs() - self.half.0).max(0.0);
                let dy = ((y as f64 - self.centre.1).abs() - self.half.1).max(0.0);
                if dx * dx + dy * dy > self.range * self.range {
                    continue;
                }
                let go = match surfaces {
                    Some(surfaces) => surfaces.at(x, y).all(|node| visit(spatial.spot(node))),
                    None => visit(Spot::new(x as i32, y as i32, None)),
                };
                if !go {
                    return;
                }
            }
        }
    }
}

/// Where `e` strikes `t` from when sent to the cell `spot`, the terrain allowing (bodies
/// aside): the cell's centre when its weapon reaches from there; else, against a building,
/// the point straight in towards the wall where it does (bodies stop on cell centres, which
/// can leave more than a melee weapon spans to a wall: StarCraft II's, Warcraft III's and
/// Dota's melee units stand against what they hit). `None` when neither.
fn stand(
    senses: &Senses,
    spatial: &Spatial,
    state: &State,
    e: &crate::entity::Entity,
    t: &crate::entity::Entity,
    weapon: &super::rules::Weapon,
    spot: Spot,
) -> Option<Fixed> {
    let (x, y) = (f64::from(spot.x), f64::from(spot.y));
    let centre = spot.fixed();
    let point = if body_range_from(spatial, e, t, x, y) <= weapon.range * weapon.range {
        centre
    } else if t.unit.is_some() {
        return None;
    } else {
        let body = spatial.body_of(e);
        let (hx, hy) = half_extents(senses.catalog, t);
        let (cx, cy) = (
            f64::from(t.position.x) / 1000.0,
            f64::from(t.position.y) / 1000.0,
        );
        let (dx, dy) = (x.clamp(cx - hx, cx + hx) - x, y.clamp(cy - hy, cy + hy) - y);
        let length = (dx * dx + dy * dy).sqrt();
        // Half the weapon's range to spare: the plan stops the walk once it is in reach.
        let walk = length - body.radius - weapon.range * 0.5;
        if length <= 0.0 || walk <= 0.0 || walk > CLOSE_IN {
            return None;
        }
        let milli = |v: f64| crate::terrain::round_half_up(v * 1000.0) as i32;
        let point = Fixed::on(
            milli(x + dx / length * walk),
            milli(y + dy / length * walk),
            spot.deck,
        );
        let (px, py) = (f64::from(point.x) / 1000.0, f64::from(point.y) / 1000.0);
        if body_range_from(spatial, e, t, px, py) > weapon.range * weapon.range
            || !spatial.clear_segment(centre, point, None, &body)
        {
            return None;
        }
        point
    };
    let eye = senses.eye_at(
        e,
        f64::from(point.x) / 1000.0,
        f64::from(point.y) / 1000.0,
        spot.deck,
    );
    senses
        .attack_clear(state, eye, t, weapon.ranged())
        .then_some(point)
}

/// Whether `actor` can get to where its weapon reaches `target`: whether a cell it might
/// strike from (as the spot search takes them, other bodies aside) lies in the region it
/// walks to over the terrain. Flying attackers get everywhere; one whose routes cannot
/// start where it stands is not judged.
pub fn reachable(
    senses: &Senses,
    spatial: &mut Spatial,
    state: &State,
    actor: EntityId,
    target: EntityId,
) -> bool {
    let _span = tracing::trace_span!("attack reachable").entered();
    let (e, t) = (
        state.entities.get(actor).expect("actor"),
        state.entities.get(target).expect("target"),
    );
    let Some(weapon) = senses.weapon(e) else {
        return false;
    };
    let body = spatial.body_of(e);
    if body.air {
        return true;
    }
    let Some(start) = spatial.route_start(
        Fixed::on(e.position.x, e.position.y, spatial.deck_of(e)),
        &body,
    ) else {
        return true;
    };
    spatial.explore(start, &body);
    let mut found = false;
    Window::new(senses, spatial, e, t, &weapon).spots(spatial, |spot| {
        found = spatial
            .node(spot)
            .is_some_and(|node| spatial.reached(start, node, &body))
            && spatial.unit_walkable(spot, &body)
            && stand(senses, spatial, state, e, t, &weapon, spot).is_some();
        !found
    });
    found
}

/// Routes `actor` to a free cell from which it can hit `target` (old `routeToAttack`),
/// and on to its stand there.
fn route_to_spot(
    senses: &Senses,
    spatial: &mut Spatial,
    state: &mut State,
    actor: EntityId,
    target: EntityId,
) -> bool {
    let (e, t) = (
        state.entities.get(actor).expect("actor"),
        state.entities.get(target).expect("target"),
    );
    let weapon = senses.weapon(e).expect("weapon");
    let body = spatial.body_of(e);
    let (ox, oy) = (
        f64::from(e.position.x) / 1000.0,
        f64::from(e.position.y) / 1000.0,
    );
    let tick = state.tick;
    // Cells allies of the same owner and locomotion already head to for this target.
    let ally = |o: &&crate::entity::Entity| {
        o.id != actor
            && o.owner == e.owner
            && o.active(tick)
            && spatial.body_of(o).air == body.air
            && o.unit
                .as_ref()
                .is_some_and(|u| u.target == Some(target) && !u.route.is_empty())
    };
    let goal = |o: &crate::entity::Entity| o.unit.as_ref().expect("unit").goal;
    let mut reserved: Vec<u32> = match senses.cache.and_then(|c| c.owned(state, e.owner)) {
        Some(ids) => ids
            .iter()
            .filter_map(|&id| state.entities.get(id))
            .filter(ally)
            .filter_map(goal)
            .collect(),
        None => state
            .entities
            .iter()
            .filter(ally)
            .filter_map(goal)
            .collect(),
    };
    reserved.sort_unstable();
    reserved.dedup();
    let window = Window::new(senses, spatial, e, t, &weapon);
    let from = Fixed::on(e.position.x, e.position.y, spatial.deck_of(e));
    // The bodies round every candidate at once, and those touching the actor.
    let scan = spatial.spot_scan(
        (window.x0 as i32, window.y0 as i32),
        (window.x1 as i32, window.y1 as i32),
        Some(actor),
        &body,
    );
    let near = spatial.near_bodies(from, Some(actor), None);
    // Whether no other body keeps the actor from stopping at `spot`: answered from the
    // scan when there is one (the terrain fit is then left to `usable`).
    let unclaimed = |spatial: &Spatial, spot: Spot| match &scan {
        Some(scan) => spatial.free_scanned(scan, spot, Some(actor), &body),
        None => true,
    };
    // Where the actor, if unclaimed at `spot`, may stop and hit the target from.
    let usable = |spatial: &Spatial, state: &State, spot: Spot| {
        let free = match &scan {
            Some(_) => spatial.unit_walkable(spot, &body),
            None => spatial.free(spot, Some(actor), Some(&body), None),
        };
        if !free {
            return None;
        }
        let e = state.entities.get(actor).expect("actor");
        let t = state.entities.get(target).expect("target");
        stand(senses, spatial, state, e, t, &weapon, spot)
    };
    // Whether the actor walks straight to `spot` past bodies and terrain.
    let straight = |spatial: &Spatial, spot: Spot| {
        let to = spot.fixed();
        !near.blocks(to)
            && spatial.unit_segment_clear(from, to, Some(actor), None, None, None)
            && spatial.clear_segment(from, to, None, &body)
    };
    // Routes the actor to `spot` and on to `stand` there.
    let go = |spatial: &mut Spatial, state: &mut State, spot: Spot, stand: Fixed| {
        let e = state.entities.get_mut(actor).expect("actor");
        if !spatial.route(e, spot, false) {
            return false;
        }
        if !stand.same_place(spot.fixed()) {
            let u = e.unit.as_mut().expect("unit");
            u.stand = Some(crate::entity::Milli {
                x: stand.x,
                y: stand.y,
            });
            if u.route.is_empty() {
                u.route = u.goal.into_iter().collect();
            }
        }
        true
    };
    // Candidates are tried in `Candidate::order` (the index keeps generation order among
    // spots of one cell). Every test before a route is a pure query of the terrain and
    // the other bodies (routing changes only the actor's own body, which no test sees), so
    // a spot another body claims is never generated, and the order of the tests is free.
    let mut candidates = Vec::new();
    let mut index = 0;
    window.spots(spatial, |spot| {
        index += 1;
        if !unclaimed(spatial, spot) {
            return true;
        }
        let node = spatial.node(spot);
        let penalty = node.is_some_and(|n| reserved.binary_search(&n).is_ok());
        let (px, py) = (f64::from(spot.x) - ox, f64::from(spot.y) - oy);
        let score = (px * px + py * py).sqrt() + if penalty { RESERVED_PENALTY } else { 0.0 };
        candidates.push(Next(Candidate {
            score,
            spot,
            index: index - 1,
        }));
        true
    });
    // Until eight detours are collected each candidate is tried in turn (popped from a
    // heap: usually only a few are needed). After that a candidate only wins by a direct
    // approach: that test runs over the rest in any order, and only the few that pass are
    // sorted and routed in turn.
    let mut detours: Vec<(Spot, Fixed)> = Vec::new();
    let mut heap = std::collections::BinaryHeap::from(candidates);
    while detours.len() < DETOURS {
        let Some(Next(c)) = heap.pop() else {
            break;
        };
        let Some(stand) = usable(spatial, state, c.spot) else {
            continue;
        };
        if straight(spatial, c.spot) && go(spatial, state, c.spot, stand) {
            return true;
        }
        detours.push((c.spot, stand));
    }
    // In a crowd most directions are blocked by a body touching the actor.
    let mut direct: Vec<(Candidate, Fixed)> = heap
        .into_vec()
        .into_iter()
        .map(|Next(c)| c)
        // Pure tests: the straight walk past the crowd fails most often, so it goes first.
        .filter(|c| straight(spatial, c.spot))
        .filter_map(|c| usable(spatial, state, c.spot).map(|stand| (c, stand)))
        .collect();
    direct.sort_unstable_by(|a, b| a.0.order(&b.0));
    for (c, stand) in &direct {
        if go(spatial, state, c.spot, *stand) {
            return true;
        }
    }
    for (spot, stand) in detours {
        if go(spatial, state, spot, stand) {
            return true;
        }
    }
    false
}
