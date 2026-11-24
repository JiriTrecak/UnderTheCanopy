//! The map editor's checks of a map's terrain as it is authored (old `playableMapError`,
//! `src/shared/map/playable.ts`, and the base rules of D167): whether each start and base
//! has room, dry and gentle ground; whether a definition may stand at a site; whether the
//! ground between starts is open to an army; and untangling placements that overlap. A
//! match never runs these: it checks its placements with [`crate::spawn::validate`].

use crate::{
    catalog::Catalog,
    setup::{Slot, SlotKind},
    spawn::{
        bases, definition, expand, formation_rotation, initial_amount, resources,
        starting_unit_position,
    },
    terrain::{
        CellBounds, Terrain,
        footprint::{
            Bounds, Extent, body_overlaps_bounds, footprint_cells, half_extents,
            placement_geometry_error, resource_center_separation,
        },
        round_half_up,
    },
};
use canopy_content::{
    Content,
    conditions::Locomotion,
    game::{Definition, Kind, StartingSetup},
    map::{PlayerStart, UtcMap, bases::Base},
    placement::{Activation, Placement},
};
use std::collections::{BTreeMap, BTreeSet};

/// Why `start` cannot stand on `map`'s terrain, by the rules [`playable`] checks: on the
/// building lattice at least 4 cells inside the playable area, with room, dry and gentle
/// ground for every race's fort and its worker formation. The map editor asks this of a
/// start before it places or moves one.
pub fn start_problem(
    map: &UtcMap,
    content: &Content,
    terrain: &Terrain,
    start: &PlayerStart,
) -> Result<(), String> {
    let hall = content.rules.starting_setup.hall();
    if hall.is_empty() {
        return fortless_start_problem(map, terrain, start);
    }
    let fort = content.definition(hall).ok_or("unknown starting fort")?;
    let area = map.playable_area();
    let (x0, z0) = (f64::from(area.x), f64::from(area.z));
    let (x1, z1) = (
        f64::from(area.x + area.width),
        f64::from(area.z + area.height),
    );
    let player = start.player;
    let rotation = f64::from(start.rotation.unwrap_or(0));
    if placement_geometry_error(fort, start.x, start.z, rotation).is_some()
        || start.x < x0 + 4.0
        || start.z < z0 + 4.0
        || start.x > x1 - 5.0
        || start.z > z1 - 5.0
    {
        return Err(format!(
            "Player {player} needs a building-grid-aligned start at least 4 navigation cells inside the map."
        ));
    }
    let resources = resources(map, terrain);
    let area = starting_area(start, &resources, content)?;
    if !area.inside(terrain.size()) {
        return Err(format!(
            "Player {player} needs room for the complete fort and worker formation."
        ));
    }
    let field = terrain.field();
    let dry = area.cells().all(|(x, z)| {
        let (x, z) = (x as f64, z as f64);
        field.sample(x, z) > field.water_at(x, z) + 0.1
    });
    if !dry {
        return Err(format!(
            "Player {player} needs dry ground for the fort and workers."
        ));
    }
    if !terrain.foundation_fits(area) {
        return Err(format!(
            "Player {player} needs flatter ground for the fort and workers."
        ));
    }
    if area
        .cells()
        .any(|(x, z)| terrain.cell(x, z).is_none_or(|c| !terrain.walkable(c)))
    {
        return Err(format!(
            "Player {player} needs open ground for the fort and workers."
        ));
    }
    Ok(())
}

/// The cells a start's forts and worker formation cover (every race's), as [`playable`]
/// checks them.
pub fn start_area(
    map: &UtcMap,
    content: &Content,
    terrain: &Terrain,
    start: &PlayerStart,
) -> Option<CellBounds> {
    starting_area(start, &resources(map, terrain), content).ok()
}

/// Why `definition` cannot stand at (`x`, `y`) on `map`'s terrain: its geometry (the
/// building lattice, cell centres), inside the playable area, every cell it covers open
/// and dry, and for a building gentle enough for its foundation.
pub fn site_problem(
    map: &UtcMap,
    terrain: &Terrain,
    definition: &Definition,
    x: f64,
    y: f64,
    rotation: f64,
) -> Option<String> {
    if let Some(error) = placement_geometry_error(definition, x, y, rotation) {
        return Some(error.to_string());
    }
    let building = definition.kind == Kind::Building;
    let cells = if building {
        footprint_cells(x, y, Extent::of(definition.footprint.as_ref()), rotation)
    } else {
        let (cx, cy) = (x.round() as i64, y.round() as i64);
        CellBounds {
            min_x: cx,
            min_y: cy,
            max_x: cx,
            max_y: cy,
        }
    };
    let area = map.playable_area();
    let inside = cells.min_x >= i64::from(area.x)
        && cells.min_y >= i64::from(area.z)
        && cells.max_x < i64::from(area.x + area.width)
        && cells.max_y < i64::from(area.z + area.height);
    if !inside {
        return Some("Inside the playable area only".into());
    }
    let field = terrain.field();
    for (cx, cy) in cells.cells() {
        let Some(cell) = terrain.cell(cx, cy) else {
            return Some("Inside the map only".into());
        };
        if !terrain.walkable(cell) {
            return Some("The ground is closed or under deep water".into());
        }
        if building
            && field.sample(cx as f64, cy as f64) <= field.water_at(cx as f64, cy as f64) + 0.1
        {
            return Some("Buildings need dry ground".into());
        }
    }
    if building && !terrain.foundation_fits(cells) {
        return Some("Choose flatter ground (no cliff or ramp under it)".into());
    }
    None
}

/// Why a start without a fort (a hero map's spawn, D198) cannot stand on `map`: inside the
/// playable area, on open ground.
fn fortless_start_problem(
    map: &UtcMap,
    terrain: &Terrain,
    start: &PlayerStart,
) -> Result<(), String> {
    let area = map.playable_area();
    let player = start.player;
    let inside = start.x >= f64::from(area.x) + 4.0
        && start.z >= f64::from(area.z) + 4.0
        && start.x <= f64::from(area.x + area.width) - 5.0
        && start.z <= f64::from(area.z + area.height) - 5.0;
    if !inside {
        return Err(format!(
            "Player {player} needs a start at least 4 navigation cells inside the map."
        ));
    }
    let open = terrain
        .cell(start.x.floor() as i64, start.z.floor() as i64)
        .is_some_and(|c| terrain.walkable(c));
    if !open {
        return Err(format!("Player {player} needs open ground at its start."));
    }
    Ok(())
}

/// Whether the map can be played on its terrain: each start on the building lattice with
/// room, dry and gentle ground for every race's fort and formation; starting halls clear
/// of resources; nothing overlapping at the start. Checked for the default setups, as
/// the map is authored.
pub fn playable(map: &UtcMap, catalog: &Catalog, terrain: &Terrain) -> Result<(), String> {
    let content = &catalog.content;
    let resources = resources(map, terrain);
    for s in &map.player_starts {
        start_problem(map, content, terrain, s)?;
    }
    resource_clearance(map, content, &resources)?;
    occupancy(map, content, terrain)?;
    for base in &map.bases {
        base_problem(map, content, terrain, base)?;
    }
    Ok(())
}

/// Why `base` cannot be played on `map` (D167), with the map's own placements and bases
/// round it: see [`base_problem_among`].
fn base_problem(
    map: &UtcMap,
    content: &Content,
    terrain: &Terrain,
    base: &Base,
) -> Result<(), String> {
    base_problem_among(map, content, terrain, base, &map.entities, &map.bases)
}

/// Why `base` cannot be played (D167) among the placements `others` and the bases
/// `bases` (its own fruit and itself among them are skipped): a main hall must fit its
/// hall spot; hall spot and fruit must keep clear of trees, placements and other bases'
/// hall spots; the ground between them must be open; and every gnaw spot must be reached
/// on foot from the hall's door, round the hall and the fruit.
pub fn base_problem_among(
    map: &UtcMap,
    content: &Content,
    terrain: &Terrain,
    base: &Base,
    others: &[Placement],
    bases: &[Base],
) -> Result<(), String> {
    use canopy_content::map::bases::{self, FRUIT_SITE, HALL_SPOT};
    let name = &base.id;
    let fort = content
        .definition(content.rules.starting_setup.hall())
        .ok_or("unknown starting fort")?;
    let rotation = f64::from(base.turn.hall_rotation());
    if let Some(problem) = site_problem(map, terrain, fort, base.x, base.z, rotation) {
        return Err(format!("{name}: no hall fits its hall spot: {problem}"));
    }
    let fruit = content
        .definition(base.fruit.as_str())
        .ok_or_else(|| format!("{name}: unknown fruit {}", base.fruit))?;
    let (fx, fz) = base.fruit_at();
    // The fruit stands as a building does: inside the playable area, on dry, open ground
    // flat enough for it (never over a cliff's edge).
    if let Some(problem) = site_problem(map, terrain, fruit, fx, fz, base.turn.fruit_rotation()) {
        return Err(format!("{name}: its fruit cannot stand there: {problem}"));
    }
    // No Nectar drop-off stands nearer its fruit than a hall spot does (D167): a mission's
    // hall, or another base's hall spot.
    let fruit_across = bases::across(fruit);
    for p in others.iter().filter(|p| p.id != base.id) {
        let Some(d) = content.definition(p.definition.as_str()) else {
            continue;
        };
        if bases::drop_off_for(content, d, fruit.id.as_str())
            && bases::too_near_fruit(
                p.position.x - fx,
                p.position.y - fz,
                fruit_across,
                bases::across(d),
            )
        {
            return Err(format!(
                "{name}: {} stands closer to its fruit than a hall may ({} cells between middles)",
                p.id,
                bases::least_reach(fruit_across, bases::across(d))
            ));
        }
    }
    if bases::drop_off_for(content, fort, fruit.id.as_str()) {
        for other in bases.iter().filter(|b| b.id != base.id) {
            if bases::too_near_fruit(other.x - fx, other.z - fz, fruit_across, HALL_SPOT) {
                return Err(format!(
                    "{name}: {}'s hall spot stands closer to its fruit than a hall may",
                    other.id
                ));
            }
        }
    }
    // The window round the base everything is checked in.
    let reach = bases::BASE_GAP + HALL_SPOT.max(FRUIT_SITE);
    let (x0, z0) = (
        (base.x.min(fx) - reach).floor() as i64,
        (base.z.min(fz) - reach).floor() as i64,
    );
    let (x1, z1) = (
        (base.x.max(fx) + reach).ceil() as i64,
        (base.z.max(fz) + reach).ceil() as i64,
    );
    let (w, h) = (x1 - x0 + 1, z1 - z0 + 1);
    let index = |x: i64, z: i64| {
        (x >= x0 && z >= z0 && x <= x1 && z <= z1).then(|| ((z - z0) * w + (x - x0)) as usize)
    };
    // Closed besides the terrain: trees, every other placement's footprint, and other
    // bases' hall spots.
    let mut closed = vec![false; (w * h) as usize];
    let close = |cells: CellBounds, closed: &mut Vec<bool>| {
        for (x, z) in cells.cells() {
            if let Some(i) = index(x, z) {
                closed[i] = true;
            }
        }
    };
    for tree in &terrain.scene().resources {
        let (x, z) = (
            tree.position.x.floor() as i64,
            tree.position.y.floor() as i64,
        );
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(i) = index(x + dx, z + dz) {
                closed[i] = true;
            }
        }
    }
    // A hall a mission places on the hall spot stands where a hall goes.
    let on_spot = |p: &&Placement| p.position.x == base.x && p.position.y == base.z;
    for p in others.iter().filter(|p| p.id != base.id && !on_spot(p)) {
        let Some(d) = content.definition(p.definition.as_str()) else {
            continue;
        };
        if d.footprint.is_none() || !matches!(d.kind, Kind::Building | Kind::Resource) {
            // A unit (a camp's creep) or an item: the cells its body covers.
            let r = d.dimensions.as_ref().map_or(0.25, |d| d.radius) + 0.5;
            let (x, z) = (p.position.x, p.position.y);
            close(
                CellBounds {
                    min_x: (x - r).floor() as i64,
                    min_y: (z - r).floor() as i64,
                    max_x: (x + r).ceil() as i64,
                    max_y: (z + r).ceil() as i64,
                },
                &mut closed,
            );
            continue;
        }
        let cells = footprint_cells(
            p.position.x,
            p.position.y,
            Extent::of(d.footprint.as_ref()),
            p.rotation,
        );
        close(cells, &mut closed);
    }
    let spot = Extent {
        width: HALL_SPOT,
        depth: HALL_SPOT,
    };
    // Other bases' lanes stay open: this base's hall and fruit may not stand in them.
    let mut lanes = vec![false; (w * h) as usize];
    for other in bases.iter().filter(|b| b.id != base.id) {
        close(footprint_cells(other.x, other.z, spot, 0.0), &mut closed);
        for (x, z) in other.lane() {
            if let Some(i) = index(x, z) {
                lanes[i] = true;
            }
        }
    }
    let in_lane = |x: i64, z: i64| index(x, z).is_some_and(|i| lanes[i]);
    let open = |x: i64, z: i64, closed: &[bool]| {
        index(x, z).is_some_and(|i| !closed[i])
            && terrain.cell(x, z).is_some_and(|c| terrain.walkable(c))
    };
    let hall = footprint_cells(
        base.x,
        base.z,
        Extent::of(fort.footprint.as_ref()),
        rotation,
    );
    if let Some((x, z)) = hall
        .cells()
        .find(|&(x, z)| !open(x, z, &closed) || in_lane(x, z))
    {
        return Err(format!(
            "{name}: its hall spot overlaps a placement, a tree or another base (at {x}, {z})"
        ));
    }
    let half = FRUIT_SITE / 2.0;
    let in_fruit = |x: i64, z: i64| {
        let (dx, dz) = ((x as f64 - fx) / half, (z as f64 - fz) / half);
        dx * dx + dz * dz <= 1.0
    };
    let fruit_cells = footprint_cells(fx, fz, Extent::of(fruit.footprint.as_ref()), 0.0);
    // Its disc stands on open ground; its whole square keeps clear of placements, trees,
    // other bases' hall spots and lanes (bodies stand off a footprint's square).
    let taken = |x: i64, z: i64| index(x, z).is_none_or(|i| closed[i]) || in_lane(x, z);
    if let Some((x, z)) = fruit_cells
        .cells()
        .find(|&(x, z)| taken(x, z) || (in_fruit(x, z) && !open(x, z, &closed)))
    {
        return Err(format!(
            "{name}: its fruit stands on closed ground or a placement (at {x}, {z})"
        ));
    }
    for (x, z) in base.lane() {
        if !open(x, z, &closed) {
            return Err(format!(
                "{name}: keep the ground between its hall spot and its fruit open (closed at {x}, {z})"
            ));
        }
    }
    // The hall and the fruit close their own ground; workers walk from the door round them.
    close(hall, &mut closed);
    for (x, z) in fruit_cells.cells().filter(|&(x, z)| in_fruit(x, z)) {
        if let Some(i) = index(x, z) {
            closed[i] = true;
        }
    }
    let (ox, oy) = fort.entrance.as_ref().map_or((0.0, 0.0), |e| (e.x, e.y));
    let (sin, cos) = canopy_content::game::eighth_turn(rotation);
    let door = (
        (base.x + ox * cos + oy * sin).round() as i64,
        (base.z - ox * sin + oy * cos).round() as i64,
    );
    // Walk from the door within the window, as ground units step (no steep steps).
    let steep = terrain.steep_edges();
    let mut reached = vec![false; (w * h) as usize];
    let mut queue = Vec::new();
    if let Some(i) = index(door.0, door.1).filter(|_| open(door.0, door.1, &closed)) {
        reached[i] = true;
        queue.push(door);
    }
    while let Some((x, z)) = queue.pop() {
        for (dx, dz) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
            let (nx, nz) = (x + i64::from(dx), z + i64::from(dz));
            let Some(i) = index(nx, nz) else {
                continue;
            };
            if reached[i]
                || !open(nx, nz, &closed)
                || steep.entered(nx as usize, nz as usize, dx, dz)
            {
                continue;
            }
            reached[i] = true;
            queue.push((nx, nz));
        }
    }
    let spots = fruit.harvesting.as_ref().map_or(&[][..], |h| &h.spots[..]);
    for (n, spot) in spots.iter().enumerate() {
        let (dx, dz) = spot.turned(base.turn.fruit_rotation());
        let (sx, sz) = ((fx + dx).round() as i64, (fz + dz).round() as i64);
        let near =
            (-1..=1).any(|a| (-1..=1).any(|b| index(sx + a, sz + b).is_some_and(|i| reached[i])));
        if !near {
            return Err(format!(
                "{name}: gnaw spot {} cannot be reached from its hall's door",
                n + 1
            ));
        }
    }
    Ok(())
}

/// Cells the map's trees close to armies: each tree's cell and its four neighbours (its
/// trunk and the bodies that cannot squeeze past it).
fn tree_cells(terrain: &Terrain) -> Vec<bool> {
    let size = terrain.size() as usize;
    let mut closed = vec![false; size * size];
    for tree in &terrain.scene().resources {
        let (x, z) = (
            tree.position.x.floor() as i64,
            tree.position.y.floor() as i64,
        );
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(c) = terrain.cell(x + dx, z + dz) {
                closed[c] = true;
            }
        }
    }
    closed
}

/// The cells ground units can reach from world (`x`, `z`): walkable cells joined across
/// their sides where no step is too steep, around the `closed` ones (trees: see
/// [`tree_cells`]). Buildings and units are left out.
fn reachable_from(terrain: &Terrain, closed: &[bool], x: f64, z: f64) -> Vec<bool> {
    let size = terrain.size() as usize;
    let mut reached = vec![false; size * size];
    let Some(first) = terrain.cell(x.floor() as i64, z.floor() as i64) else {
        return reached;
    };
    let steep = terrain.steep_edges();
    let mut queue = vec![first];
    reached[first] = true;
    while let Some(cell) = queue.pop() {
        let (cx, cz) = (cell % size, cell / size);
        for (dx, dz) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
            let (nx, nz) = (cx as i64 + i64::from(dx), cz as i64 + i64::from(dz));
            let Some(next) = terrain.cell(nx, nz) else {
                continue;
            };
            if reached[next]
                || closed.get(next).copied().unwrap_or(false)
                || !terrain.walkable(next)
                || steep.entered(nx as usize, nz as usize, dx, dz)
            {
                continue;
            }
            reached[next] = true;
            queue.push(next);
        }
    }
    reached
}

/// Cells (radius) the largest bodies armies field keep from cliffs, deep water and trees:
/// a hero twice a warrior's size. Lanes narrower than twice this close to them, and
/// computer players' routes give up there.
const ARMY_RADIUS: i64 = 2;

/// `closed` grown by `radius` cells (square), with the cells beside steep steps and
/// those that are not walkable closed first: where a body of that radius cannot stand.
fn narrowed(terrain: &Terrain, closed: &[bool], radius: i64) -> Vec<bool> {
    let size = terrain.size() as i64;
    let steep = terrain.steep_edges();
    let blocked = |x: i64, z: i64| {
        let c = (z * size + x) as usize;
        closed[c]
            || !terrain.walkable(c)
            || [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|&(dx, dz)| steep.entered(x as usize, z as usize, dx, dz))
    };
    // Distance (square rings) to the nearest blocked cell, up to `radius`.
    let mut out = vec![false; (size * size) as usize];
    let mut frontier: Vec<(i64, i64)> = Vec::new();
    for z in 0..size {
        for x in 0..size {
            if blocked(x, z) {
                out[(z * size + x) as usize] = true;
                frontier.push((x, z));
            }
        }
    }
    for _ in 0..radius {
        let mut next = Vec::new();
        for (x, z) in frontier {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let (nx, nz) = (x + dx, z + dz);
                    if nx >= 0 && nz >= 0 && nx < size && nz < size {
                        let c = (nz * size + nx) as usize;
                        if !out[c] {
                            out[c] = true;
                            next.push((nx, nz));
                        }
                    }
                }
            }
        }
        frontier = next;
    }
    out
}

/// The most unreachable places [`connected`] names; the rest are counted.
const UNREACHABLE_SHOWN: usize = 10;

/// Whether armies, their largest bodies included, can walk from the first start to every
/// other start, every camp and every resource placement (amber), around cliffs, deep water
/// and trees. Computer players march at what they cannot reach and stay stuck there. The
/// error names every place that cannot be reached (the first [`UNREACHABLE_SHOWN`]).
pub fn connected(map: &UtcMap, terrain: &Terrain) -> Result<(), String> {
    let all = unreachable(map, terrain);
    if all.is_empty() {
        return Ok(());
    }
    let first = map.player_starts.first().map_or(1, |s| s.player);
    let mut named: Vec<String> = all
        .iter()
        .take(UNREACHABLE_SHOWN)
        .map(|u| format!("{} ({:.0}, {:.0})", u.name, u.x, u.z))
        .collect();
    if all.len() > UNREACHABLE_SHOWN {
        named.push(format!("{} more", all.len() - UNREACHABLE_SHOWN));
    }
    Err(format!(
        "{} cannot be reached on foot from Player {first}'s start: {}.",
        named.join(", "),
        clearance_note()
    ))
}

/// Why armies cannot pass, with the clearance [`connected`] checks.
pub fn clearance_note() -> String {
    format!(
        "cliffs, deep water or trees close the way, or leave it narrower than {} cells (armies keep {} cells clear of them either side, for their largest bodies)",
        2 * ARMY_RADIUS + 1,
        ARMY_RADIUS
    )
}

/// A place armies cannot reach from the first start.
#[derive(Debug, Clone, PartialEq)]
pub struct Unreachable {
    /// What it is: "Player 2's start", a camp's or placement's id.
    pub name: String,
    /// Where it stands (world cells).
    pub x: f64,
    pub z: f64,
}

/// Every start, camp and resource placement armies cannot walk to from the first start
/// (see [`connected`]), in the map's order: starts, camps, placements.
pub fn unreachable(map: &UtcMap, terrain: &Terrain) -> Vec<Unreachable> {
    let mut out = Vec::new();
    let Some(first) = map.player_starts.first() else {
        return out;
    };
    // Buildings are left out, so the fort's own cells count as ground.
    let closed = narrowed(terrain, &tree_cells(terrain), ARMY_RADIUS);
    let reached = reachable_from(terrain, &closed, first.x, first.z);
    for s in &map.player_starts[1..] {
        if !near(terrain, &reached, s.x, s.z, 6) {
            out.push(Unreachable {
                name: format!("Player {}'s start", s.player),
                x: s.x,
                z: s.z,
            });
        }
    }
    for camp in &map.camps {
        if !near(terrain, &reached, camp.home.x, camp.home.y, 5) {
            out.push(Unreachable {
                name: camp.id.to_string(),
                x: camp.home.x,
                z: camp.home.y,
            });
        }
    }
    let members: std::collections::BTreeSet<&str> = map
        .camps
        .iter()
        .flat_map(|c| c.members.iter().map(String::as_str))
        .collect();
    for e in map.entities.iter().filter(|e| {
        e.owner == canopy_content::placement::Owner::Nobody && !members.contains(e.id.as_str())
    }) {
        // A base's fruit (D167) is reached at its edge, as its gnaw spots are.
        let reach = if map.base_of(&e.id).is_some() {
            5 + (canopy_content::map::bases::FRUIT_SITE / 2.0) as i64
        } else {
            5
        };
        if !near(terrain, &reached, e.position.x, e.position.y, reach) {
            out.push(Unreachable {
                name: e.id.to_string(),
                x: e.position.x,
                z: e.position.y,
            });
        }
    }
    out
}

/// Whether any cell within `radius` of world (`x`, `z`) is reached.
fn near(terrain: &Terrain, reached: &[bool], x: f64, z: f64, radius: i64) -> bool {
    let (cx, cz) = (x.floor() as i64, z.floor() as i64);
    (-radius..=radius).any(|dz| {
        (-radius..=radius).any(|dx| {
            dx * dx + dz * dz <= radius * radius
                && terrain.cell(cx + dx, cz + dz).is_some_and(|c| reached[c])
        })
    })
}

/// Cells a start needs for its fort and the formation of every race and selectable hero
/// (old `startingArea`).
fn starting_area(
    start: &PlayerStart,
    resources: &[&Placement],
    content: &Content,
) -> Result<CellBounds, String> {
    let rules = &content.rules;
    let setups: Vec<&StartingSetup> = if rules.races.is_empty() {
        vec![&rules.starting_setup]
    } else {
        rules
            .races
            .values()
            .map(|r| r.starting_setup.as_ref().unwrap_or(&rules.starting_setup))
            .collect()
    };
    let rotation = f64::from(start.rotation.unwrap_or(0));
    let (mut lo_x, mut hi_x, mut lo_z, mut hi_z) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for setup in setups {
        // A setup without a fort takes only its units' room (D198).
        let half = match &setup.fort {
            Some(id) => {
                let fort = content
                    .definition(id.as_str())
                    .ok_or_else(|| format!("unknown fort {id}"))?;
                half_extents(Extent::of(fort.footprint.as_ref()), rotation)
            }
            None => (0.0, 0.0),
        };
        lo_x = lo_x.min(start.x - half.0);
        hi_x = hi_x.max(start.x + half.0);
        lo_z = lo_z.min(start.z - half.1);
        hi_z = hi_z.max(start.z + half.1);
        let facing = formation_rotation(start, setup, resources, content);
        let heroes = setup.hero.iter().flat_map(|h| {
            h.choices
                .iter()
                .map(move |id| (id, (h.offset.x, h.offset.y)))
        });
        let formation = setup
            .units
            .iter()
            .map(|u| (&u.definition, (u.offset.x, u.offset.y)))
            .chain(heroes);
        for (id, (ox, oy)) in formation {
            let (x, y) = starting_unit_position(start.x, start.z, facing, ox, oy)?;
            let radius = content
                .definition(id.as_str())
                .and_then(|d| d.dimensions.as_ref())
                .map_or(0.0, |d| d.radius);
            lo_x = lo_x.min(x - radius);
            hi_x = hi_x.max(x + radius);
            lo_z = lo_z.min(y - radius);
            hi_z = hi_z.max(y + radius);
        }
    }
    Ok(CellBounds {
        min_x: lo_x.floor() as i64,
        min_y: lo_z.floor() as i64,
        max_x: hi_x.ceil() as i64,
        max_y: hi_z.ceil() as i64,
    })
}

/// Starting halls keep the same resource access lane construction requires (old
/// `startingResourceClearanceError`).
fn resource_clearance(
    map: &UtcMap,
    content: &Content,
    resources: &[&Placement],
) -> Result<(), String> {
    if !bases(map) {
        return Ok(());
    }
    if content.rules.starting_setup.hall().is_empty() {
        return Ok(());
    }
    let hall = content
        .definition(content.rules.starting_setup.hall())
        .ok_or("unknown starting fort")?;
    for s in &map.player_starts {
        for resource in resources {
            let d = definition(content, resource)?;
            let Some(clearance) = d.construction_clearance else {
                continue;
            };
            if resource.activation == Some(Activation::Script)
                || initial_amount(resource, content) == 0
            {
                continue;
            }
            let (min_x, min_y) = resource_center_separation(
                Extent::of(hall.footprint.as_ref()),
                Extent::of(d.footprint.as_ref()),
                f64::from(clearance),
                f64::from(s.rotation.unwrap_or(0)),
                resource.rotation,
            );
            if (s.x - resource.position.x).abs() < min_x
                && (s.z - resource.position.y).abs() < min_y
            {
                return Err(format!(
                    "Player {}: {} is too close to {}; leave at least {min_x} cells horizontally or {min_y} cells vertically between centers.",
                    s.player, hall.name, d.name
                ));
            }
        }
    }
    Ok(())
}

/// A standing unit body at the start.
struct Body<'a> {
    id: &'a str,
    x: f64,
    y: f64,
    radius: f64,
    height: f64,
    floor: f64,
    air: bool,
}

/// Nothing overlaps at the start (old `placementOccupancyError`): footprints of buildings
/// and standing resources share no cell on the same floor; unit bodies stay on the map,
/// off static footprints, and apart from each other.
fn occupancy(map: &UtcMap, content: &Content, terrain: &Terrain) -> Result<(), String> {
    // Every start seated, with the default race and hero (as a person would sit).
    let every: Vec<Slot> = map
        .player_starts
        .iter()
        .map(|s| Slot {
            difficulty: Default::default(),
            player: s.player.saturating_sub(1),
            kind: SlotKind::Human,
            name: None,
            team: None,
            hero: None,
            race: None,
        })
        .collect();
    let placements = expand(map, content, terrain, &every, 0)?.list;
    let size = terrain.size();
    let limit = f64::from(size) - 0.5;
    let layered = placements.iter().any(|p| p.position.surface.is_some());
    let floor = |x: f64, y: f64, surface: Option<&str>| {
        if layered {
            terrain.floor(x, y, surface).unwrap_or(0.0)
        } else {
            0.0
        }
    };
    let cell_index = |x: i64, y: i64| (y * i64::from(size) + x) as usize;
    let mut occupied: BTreeMap<usize, Vec<(&str, f64)>> = BTreeMap::new();
    let mut units: Vec<Body> = Vec::new();
    let mut unit_cells: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut max_radius = 0.0f64;
    for p in &placements {
        let d = definition(content, p)?;
        let amount = p.initial_state.as_ref().and_then(|s| s.amount);
        if d.kind == Kind::Item || (d.kind == Kind::Resource && amount == Some(0)) {
            continue;
        }
        let scripted = p.activation == Some(Activation::Script);
        let (x, y) = (p.position.x, p.position.y);
        let surface = p.position.surface.as_deref();
        if d.kind == Kind::Unit {
            let dimensions = d
                .dimensions
                .as_ref()
                .ok_or_else(|| format!("{}: unit without dimensions", p.id))?;
            let radius = dimensions.radius;
            if x - radius < -0.5 || y - radius < -0.5 || x + radius > limit || y + radius > limit {
                return Err(format!("{}: body is outside the playable map", p.id));
            }
            // Deferred units may emerge from an occupied cage.
            if scripted {
                continue;
            }
            let air =
                d.behaviors.movement.as_ref().and_then(|m| m.locomotion) == Some(Locomotion::Air);
            max_radius = max_radius.max(radius);
            let cell = cell_index(round_half_up(x) as i64, round_half_up(y) as i64);
            unit_cells.entry(cell).or_default().push(units.len());
            units.push(Body {
                id: &p.id,
                x,
                y,
                radius,
                height: dimensions.height,
                floor: floor(x, y, surface),
                air,
            });
            continue;
        }
        let bounds = footprint_cells(x, y, Extent::of(d.footprint.as_ref()), p.rotation);
        for (cx, cy) in bounds.cells() {
            if terrain.cell(cx, cy).is_none() {
                return Err(format!("{}: footprint is outside the playable map", p.id));
            }
            // Deferred scenery may replace a destroyed object.
            if scripted {
                continue;
            }
            let height = floor(cx as f64, cy as f64, surface);
            let column = occupied.entry(cell_index(cx, cy)).or_default();
            if let Some((other, _)) = column.iter().find(|(_, h)| (h - height).abs() < 2.0) {
                return Err(format!("{}: overlaps {other}", p.id));
            }
            column.push((&p.id, height));
        }
    }
    let last = i64::from(size) - 1;
    let milli = |v: f64| round_half_up(v * 1000.0) as i64;
    for unit in &units {
        // Static footprints meet the square navigation body; units meet as circles.
        if !unit.air {
            let y0 = (crate::math::add_half_floor(unit.y - unit.radius) as i64).max(0);
            let y1 = (crate::math::add_half_floor(unit.y + unit.radius) as i64).min(last);
            let x0 = (crate::math::add_half_floor(unit.x - unit.radius) as i64).max(0);
            let x1 = (crate::math::add_half_floor(unit.x + unit.radius) as i64).min(last);
            for cy in y0..=y1 {
                for cx in x0..=x1 {
                    let cell = Bounds {
                        min_x: cx as f64 - 0.5,
                        min_y: cy as f64 - 0.5,
                        max_x: cx as f64 + 0.5,
                        max_y: cy as f64 + 0.5,
                    };
                    let column = occupied.get(&cell_index(cx, cy)).into_iter().flatten();
                    for (other, height) in column {
                        if (height - unit.floor).abs() < 2.0
                            && body_overlaps_bounds(unit.x, unit.y, unit.radius, cell)
                        {
                            return Err(format!("{}: body overlaps {other}", unit.id));
                        }
                    }
                }
            }
        }
        let reach = unit.radius + max_radius;
        let y0 = ((unit.y - reach).floor() as i64).max(0);
        let y1 = ((unit.y + reach).ceil() as i64).min(last);
        let x0 = ((unit.x - reach).floor() as i64).max(0);
        let x1 = ((unit.x + reach).ceil() as i64).min(last);
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                for &index in unit_cells.get(&cell_index(cx, cy)).into_iter().flatten() {
                    let other = &units[index];
                    if other.id >= unit.id || other.air != unit.air {
                        continue;
                    }
                    if layered
                        && (unit.floor >= other.floor + other.height
                            || other.floor >= unit.floor + unit.height)
                    {
                        continue;
                    }
                    let dx = milli(unit.x) - milli(other.x);
                    let dy = milli(unit.y) - milli(other.y);
                    let separation = milli(unit.radius) + milli(other.radius);
                    if dx * dx + dy * dy < separation * separation {
                        return Err(format!("{}: overlaps {}", unit.id, other.id));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Moves the map's own units that would overlap at the start ([`occupancy`]): a body on a
/// building or standing resource, or on another body, steps to the nearest cell centre
/// (within 12 cells) on walkable ground where it overlaps nothing; units placed earlier
/// in the map keep their spot. For camps laid out before their creeps' bodies grew, and
/// for imports. Returns the ids moved and those that found no room. Maps with decks are
/// left alone.
pub fn untangle(
    map: &mut UtcMap,
    content: &Content,
    terrain: &Terrain,
) -> Result<(Vec<String>, Vec<String>), String> {
    let every: Vec<Slot> = map
        .player_starts
        .iter()
        .map(|s| Slot {
            difficulty: Default::default(),
            player: s.player.saturating_sub(1),
            kind: SlotKind::Human,
            name: None,
            team: None,
            hero: None,
            race: None,
        })
        .collect();
    let placements = expand(map, content, terrain, &every, 0)?.list;
    if placements.iter().any(|p| p.position.surface.is_some()) {
        return Ok((Vec::new(), Vec::new()));
    }
    let size = terrain.size();
    let limit = f64::from(size) - 0.5;
    let last = i64::from(size) - 1;
    let mut occupied = BTreeSet::new();
    // (radius, air) of every unit placement, by id.
    let mut units: BTreeMap<&str, (f64, bool)> = BTreeMap::new();
    for p in &placements {
        let d = definition(content, p)?;
        let amount = p.initial_state.as_ref().and_then(|s| s.amount);
        if d.kind == Kind::Item
            || (d.kind == Kind::Resource && amount == Some(0))
            || p.activation == Some(Activation::Script)
        {
            continue;
        }
        if d.kind == Kind::Unit {
            let radius = d.dimensions.as_ref().map_or(0.0, |b| b.radius);
            let air =
                d.behaviors.movement.as_ref().and_then(|m| m.locomotion) == Some(Locomotion::Air);
            units.insert(&p.id, (radius, air));
            continue;
        }
        let bounds = footprint_cells(
            p.position.x,
            p.position.y,
            Extent::of(d.footprint.as_ref()),
            p.rotation,
        );
        occupied.extend(bounds.cells());
    }
    let clear_of_statics = |x: f64, y: f64, radius: f64| {
        let y0 = (crate::math::add_half_floor(y - radius) as i64).max(0);
        let y1 = (crate::math::add_half_floor(y + radius) as i64).min(last);
        let x0 = (crate::math::add_half_floor(x - radius) as i64).max(0);
        let x1 = (crate::math::add_half_floor(x + radius) as i64).min(last);
        (y0..=y1).all(|cy| {
            (x0..=x1).all(|cx| {
                !occupied.contains(&(cx, cy))
                    || !body_overlaps_bounds(
                        x,
                        y,
                        radius,
                        Bounds {
                            min_x: cx as f64 - 0.5,
                            min_y: cy as f64 - 0.5,
                            max_x: cx as f64 + 0.5,
                            max_y: cy as f64 + 0.5,
                        },
                    )
            })
        })
    };
    let mut offsets: Vec<(i64, i64)> = (-12..=12)
        .flat_map(|i| (-12..=12).map(move |j| (i, j)))
        .filter(|(i, j)| i * i + j * j <= 144)
        .collect();
    offsets.sort_by_key(|&(i, j)| (i * i + j * j, j, i));
    let movable: BTreeSet<&str> = map
        .entities
        .iter()
        .filter(|p| units.contains_key(p.id.as_str()))
        .map(|p| p.id.as_str())
        .collect();
    // Bodies that stay: the starts' units; then each map unit once it has its spot.
    let mut standing: Vec<(f64, f64, f64, bool)> = placements
        .iter()
        .filter(|p| !movable.contains(p.id.as_str()))
        .filter_map(|p| {
            let &(r, air) = units.get(p.id.as_str())?;
            Some((p.position.x, p.position.y, r, air))
        })
        .collect();
    let (mut moved, mut stuck) = (Vec::new(), Vec::new());
    for p in map.entities.iter_mut() {
        let Some(&(radius, air)) = units.get(p.id.as_str()) else {
            continue;
        };
        let fits = |x: f64, y: f64| {
            x - radius >= -0.5
                && y - radius >= -0.5
                && x + radius <= limit
                && y + radius <= limit
                && (air
                    || (terrain
                        .cell(round_half_up(x) as i64, round_half_up(y) as i64)
                        .is_some_and(|c| terrain.walkable(c))
                        && clear_of_statics(x, y, radius)))
                && standing.iter().all(|&(ox, oy, or, oair)| {
                    // As the start's check measures: milli-cells, squared.
                    let milli = |v: f64| round_half_up(v * 1000.0) as i64;
                    let (dx, dy) = (milli(ox) - milli(x), milli(oy) - milli(y));
                    let apart = milli(or) + milli(radius);
                    oair != air || dx * dx + dy * dy >= apart * apart
                })
        };
        let (x0, y0) = (p.position.x, p.position.y);
        let spot = offsets
            .iter()
            .map(|&(dx, dy)| (x0 + dx as f64, y0 + dy as f64))
            .find(|&(x, y)| fits(x, y));
        match spot {
            Some((x, y)) => {
                if (x, y) != (x0, y0) {
                    p.position.x = x;
                    p.position.y = y;
                    moved.push(p.id.clone());
                }
                standing.push((x, y, radius, air));
            }
            None => {
                stuck.push(p.id.clone());
                standing.push((x0, y0, radius, air));
            }
        }
    }
    Ok((moved, stuck))
}
