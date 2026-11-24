//! Turns a map's starts and old amber sites into bases (D167): each start becomes a main
//! base whose fruit takes the place of the amber nearest it, and every other amber site
//! (a cluster of nodes) an expansion with a hall spot worked out beside it. What MCP's
//! `map_convert_bases` does, so any older map converts the same way.

use canopy_content::{
    Content,
    game::{Definition, Kind},
    map::{
        PlayerStart, UtcMap,
        bases::{self, Base, BaseDecal, BaseKind, Turn},
    },
    placement::{Owner, Placement},
};
use canopy_sim::terrain::Terrain;

/// Amber nodes this close to a cluster's node join it (cells).
const CLUSTER: f64 = 20.0;
/// A start takes the amber whose middle lies this close (cells).
const HOME: f64 = 56.0;

/// What a conversion makes.
#[derive(Debug, Clone, Default)]
pub struct Conversion {
    pub bases: Vec<Base>,
    /// The old amber nodes it replaces (placement ids).
    pub removed: Vec<String>,
    /// Players whose starts became main bases.
    pub starts: Vec<u8>,
    /// What it could not do as asked, one line each.
    pub notes: Vec<String>,
}

/// Whether placement `p` is an old amber node: a finite mine of the content without gnaw
/// spots, or a definition the content no longer has whose id ends in `amber-mine`.
pub fn old_amber(content: &Content, p: &Placement) -> bool {
    match content.definition(p.definition.as_str()) {
        Some(d) => mine_without_spots(d),
        None => p.definition.as_str().ends_with("amber-mine"),
    }
}

fn mine_without_spots(d: &Definition) -> bool {
    d.kind == Kind::Building
        && d.resource_yield.is_some_and(|y| y > 0)
        && d.harvesting
            .as_ref()
            .is_some_and(|h| h.spots.is_empty() && !h.needs_building() && !h.endless())
}

/// The amount a node holds: its own, else its definition's yield, else 2500.
fn amount(content: &Content, p: &Placement) -> u32 {
    p.initial_state
        .as_ref()
        .and_then(|s| s.amount)
        .or_else(|| content.definition(p.definition.as_str())?.resource_yield)
        .unwrap_or(2500)
}

/// The eight turns ordered by how nearly each points from (`x`, `z`) towards (`tx`, `tz`)
/// (north is z = 0).
fn turns_towards(x: f64, z: f64, tx: f64, tz: f64) -> Vec<Turn> {
    let (dx, dz) = (tx - x, tz - z);
    let mut turns = Turn::ALL.to_vec();
    turns.sort_by(|a, b| {
        let along = |t: &Turn| {
            let (sx, sz) = t.step();
            let n = (f64::from(sx * sx + sz * sz)).sqrt();
            -(f64::from(sx) * dx + f64::from(sz) * dz) / n
        };
        along(a).total_cmp(&along(b)).then(a.cmp(b))
    });
    turns
}

/// One old resource node: a placement's id (none for an imported one), where it stands and
/// what it holds.
#[derive(Debug, Clone)]
pub struct Node {
    pub id: Option<String>,
    pub x: f64,
    pub z: f64,
    pub amount: u32,
}

/// Converts `map` (as loaded, its bases expanded): `fruit` is the fruit kind new bases
/// hold, `decal` the decal they get. Bases already on the map stay as they are.
pub fn convert(
    map: &UtcMap,
    content: &Content,
    terrain: &Terrain,
    fruit: &str,
    decal: Option<BaseDecal>,
) -> Conversion {
    let nodes = map
        .entities
        .iter()
        .filter(|p| p.owner == Owner::Nobody && old_amber(content, p))
        .map(|p| Node {
            id: Some(p.id.clone()),
            x: p.position.x,
            z: p.position.y,
            amount: amount(content, p),
        })
        .collect();
    bases_for(map, content, terrain, fruit, decal, nodes)
}

/// The bases for `map`'s starts and the resource `nodes` (each not among its entities, or
/// one to take away): clusters of nodes become the fruit of the start nearest them, or
/// expansions.
pub fn bases_for(
    map: &UtcMap,
    content: &Content,
    terrain: &Terrain,
    fruit: &str,
    decal: Option<BaseDecal>,
    nodes: Vec<Node>,
) -> Conversion {
    let mut out = Conversion::default();
    let fruit_yield = content
        .definition(fruit)
        .and_then(|d| d.resource_yield)
        .unwrap_or(0);
    // Clusters: nodes within reach of each other, chained (a node near two clusters joins
    // them), in map order.
    let mut clusters: Vec<Vec<&Node>> = Vec::new();
    for p in &nodes {
        let near = |c: &Vec<&Node>| c.iter().any(|q| (q.x - p.x).hypot(q.z - p.z) <= CLUSTER);
        let hits: Vec<usize> = (0..clusters.len())
            .filter(|&i| near(&clusters[i]))
            .collect();
        match hits.split_first() {
            None => clusters.push(vec![p]),
            Some((&first, rest)) => {
                for &i in rest.iter().rev() {
                    let joined = clusters.remove(i);
                    clusters[first].extend(joined);
                }
                clusters[first].push(p);
            }
        }
    }
    let middle = |c: &[&Node]| {
        let n = c.len() as f64;
        (
            c.iter().map(|p| p.x).sum::<f64>() / n,
            c.iter().map(|p| p.z).sum::<f64>() / n,
        )
    };
    let size = f64::from(map.size);
    // What stays on the map: everything but the old nodes, and the bases made so far.
    let gone = |id: &str| nodes.iter().any(|n| n.id.as_deref() == Some(id));
    let mut others: Vec<Placement> = map
        .entities
        .iter()
        .filter(|p| !gone(&p.id) && map.base_of(&p.id).is_none())
        .cloned()
        .collect();
    let mut made: Vec<Base> = map.bases.clone();
    let mut taken = vec![false; clusters.len()];
    let mut next = 1 + made.len();
    let mut fresh_id = |made: &[Base]| loop {
        let id = format!("base.{next}");
        next += 1;
        if !made.iter().any(|b| b.id == id) && !map.entities.iter().any(|e| e.id == id) {
            break id;
        }
    };
    let nectar = |cluster: Option<&Vec<&Node>>| {
        cluster
            // At most the kind's full yield (what a site may start with).
            .map(|c| c.iter().map(|p| p.amount).sum::<u32>().min(fruit_yield))
            .filter(|&n| n != fruit_yield && n > 0)
    };
    let fits = |base: &Base, others: &[Placement], made: &[Base]| {
        canopy_sim::mapcheck::base_problem_among(map, content, terrain, base, others, made)
    };
    let mut starts: Vec<&PlayerStart> = map
        .player_starts
        .iter()
        .filter(|s| !made.iter().any(|b| b.player == Some(s.player)))
        // A testbed's start is only where its camera looks: no hall stands there.
        .filter(|_| !map.sandbox)
        .collect();
    starts.sort_by_key(|s| s.player);
    for start in starts {
        // The nearest cluster nobody has taken, if near enough.
        let home = (0..clusters.len())
            .filter(|&i| !taken[i])
            .map(|i| {
                let (x, z) = middle(&clusters[i]);
                (i, (x - start.x).hypot(z - start.z))
            })
            .filter(|&(_, d)| d <= HOME)
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            .map(|(i, _)| i);
        let toward = match home {
            Some(i) => middle(&clusters[i]),
            None => (size / 2.0, size / 2.0),
        };
        let (x, z) = if bases::on_lattice(start.x, start.z) {
            (start.x, start.z)
        } else {
            bases::snap(start.x, start.z)
        };
        let id = fresh_id(&made);
        let mut first_problem = None;
        let mut chosen = None;
        // The start's own spot first, every turn; then spots a few blocks off, nearest
        // first, where the start has no room for its fruit.
        let mut spots: Vec<(f64, f64)> = Vec::new();
        for dz in -3..=3 {
            for dx in -3..=3 {
                spots.push((x + f64::from(dx) * 2.0, z + f64::from(dz) * 2.0));
            }
        }
        spots.sort_by(|a, b| {
            let d = |p: &(f64, f64)| (p.0 - x).hypot(p.1 - z);
            d(a).total_cmp(&d(b))
                .then(a.0.total_cmp(&b.0))
                .then(a.1.total_cmp(&b.1))
        });
        let candidates: Vec<(f64, f64, Turn)> = spots
            .iter()
            .flat_map(|&(hx, hz)| {
                turns_towards(hx, hz, toward.0, toward.1)
                    .into_iter()
                    .map(move |t| (hx, hz, t))
            })
            .collect();
        for (x, z, turn) in candidates {
            let base = Base {
                id: id.clone(),
                kind: BaseKind::Main,
                player: Some(start.player),
                x,
                z,
                turn,
                fruit: canopy_content::Id::new(fruit).expect("a fruit id"),
                nectar: nectar(home.map(|i| &clusters[i])),
                decal: decal.clone(),
                locked: None,
                team: None,
            };
            match fits(&base, &others, &made) {
                Ok(()) => {
                    chosen = Some(base);
                    break;
                }
                Err(why) => {
                    first_problem.get_or_insert(why);
                }
            }
        }
        // The old amber goes either way: the content no longer has it.
        if let Some(i) = home {
            taken[i] = true;
            out.removed
                .extend(clusters[i].iter().filter_map(|p| p.id.clone()));
        }
        match chosen {
            Some(base) => {
                if (base.x, base.z) != (x, z) {
                    out.notes.push(format!(
                        "Player {}'s hall spot moved from {x}, {z} to {}, {} to make room for its fruit",
                        start.player, base.x, base.z
                    ));
                }
                others.push(base.fruit_placement());
                out.starts.push(start.player);
                made.push(base.clone());
                out.bases.push(base);
            }
            None => out.notes.push(format!(
                "Player {}'s start stays a start without fruit: no base fits ({})",
                start.player,
                first_problem.unwrap_or_default()
            )),
        }
    }
    // Every other cluster: an expansion, its fruit as near the cluster's middle as fits,
    // its hall spot on the side facing the map's middle first, or the nearest owned hall.
    for i in 0..clusters.len() {
        if taken[i] {
            continue;
        }
        let (cx, cz) = middle(&clusters[i]);
        let id = fresh_id(&made);
        // A hall a mission placed beside the amber stands on the hall spot.
        let placed_hall = map
            .entities
            .iter()
            .filter(|p| p.owner != Owner::Nobody)
            .filter(|p| {
                content.definition(p.definition.as_str()).is_some_and(|d| {
                    d.behaviors
                        .storage
                        .as_ref()
                        .is_some_and(|s| s.dropoff == Some(true) && s.gathering.is_some())
                })
            })
            .filter(|p| bases::on_lattice(p.position.x, p.position.y))
            .map(|p| {
                (
                    p.position.x,
                    p.position.y,
                    (p.position.x - cx).hypot(p.position.y - cz),
                )
            })
            .filter(|h| h.2 <= HOME)
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let mut candidates: Vec<(f64, f64, Turn, f64)> = Vec::new();
        if let Some((hx, hz, _)) = placed_hall {
            for turn in turns_towards(hx, hz, cx, cz) {
                candidates.push((hx, hz, turn, -1.0));
            }
        }
        // The fruit within a few blocks of the cluster's middle, the hall on each side of
        // it; nearest first, then the side towards the map's middle.
        for dz in -6..=6 {
            for dx in -6..=6 {
                let (fx, fz) = (cx + f64::from(dx) * 2.0, cz + f64::from(dz) * 2.0);
                for turn in turns_towards(size / 2.0, size / 2.0, fx, fz) {
                    let (ox, oz) = turn.offset();
                    let (hx, hz) = bases::snap(fx - ox, fz - oz);
                    let (gx, gz) = (hx + ox, hz + oz);
                    let shift = (gx - cx).hypot(gz - cz);
                    candidates.push((hx, hz, turn, shift));
                }
            }
        }
        candidates.sort_by(|a, b| a.3.total_cmp(&b.3));
        let mut first_problem = None;
        let mut chosen = None;
        for (hx, hz, turn, _) in candidates {
            let base = Base {
                id: id.clone(),
                kind: BaseKind::Expansion,
                player: None,
                x: hx,
                z: hz,
                turn,
                fruit: canopy_content::Id::new(fruit).expect("a fruit id"),
                nectar: nectar(Some(&clusters[i])),
                decal: decal.clone(),
                locked: None,
                team: None,
            };
            match fits(&base, &others, &made) {
                Ok(()) => {
                    chosen = Some(base);
                    break;
                }
                Err(why) => {
                    first_problem.get_or_insert(why);
                }
            }
        }
        out.removed
            .extend(clusters[i].iter().filter_map(|p| p.id.clone()));
        match chosen {
            Some(base) => {
                others.push(base.fruit_placement());
                made.push(base.clone());
                out.bases.push(base);
            }
            None => out.notes.push(format!(
                "The amber at {cx:.0}, {cz:.0} ({} nodes) is gone: no expansion fits there ({})",
                clusters[i].len(),
                first_problem.unwrap_or_default()
            )),
        }
    }
    out
}
