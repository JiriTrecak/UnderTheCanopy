//! What maps are furnished with: bases (D167) and creep camps, placed as the block
//! editor's Place and MCP's `map_place` do; a level pad as patches over the heights; the
//! ground's height; the scenery that counts as trees and as props. (The brush editor of M3 was removed with D81: maps are made in blocks.)

use canopy_content::{
    Content,
    game::Kind,
    map::{MAP_HALO, UtcMap},
};
use serde_json::{Value, json};

/// A step between neighbouring vertices above this is a cliff (the simulation's 90 cm).
pub const CLIFF_STEP: f32 = 0.9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Easy,
    Medium,
    Hard,
}

impl Tier {
    pub const ALL: [Tier; 3] = [Tier::Easy, Tier::Medium, Tier::Hard];

    pub fn name(self) -> &'static str {
        match self {
            Tier::Easy => "easy",
            Tier::Medium => "medium",
            Tier::Hard => "hard",
        }
    }

    /// Its name as a tile's tag shows it.
    pub fn title(self) -> &'static str {
        match self {
            Tier::Easy => "Easy",
            Tier::Medium => "Medium",
            Tier::Hard => "Hard",
        }
    }

    /// The camp's summed creep levels (up to 9 easy, 10 to 19 medium, 20 and more
    /// hard).
    fn levels(self) -> (u32, u32) {
        match self {
            Tier::Easy => (5, 8),
            Tier::Medium => (12, 17),
            Tier::Hard => (21, 27),
        }
    }
}

/// What can be placed with a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Camp,
}

/// The placement settings and the selection of a map's session.
#[derive(Debug, Clone)]
pub struct Tools {
    /// The strength of new camps.
    pub tier: Tier,
    /// The side of its hall a new base's fruit sits on (D167); towards the map's middle
    /// when none is chosen.
    pub turn: Option<canopy_content::map::bases::Turn>,
    /// The fruit kind of new bases; the content's first when none is chosen.
    pub fruit: Option<String>,
    /// The turn the base ghost last showed (Q and E turn from it).
    pub shown: Option<canopy_content::map::bases::Turn>,
    /// The creeps of new camps; picked by the place for the tier when none.
    pub camp: Option<Composition>,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            tier: Tier::Easy,
            turn: None,
            fruit: None,
            shown: None,
            camp: None,
        }
    }
}

/// What the select tool picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Picked {
    Start,
    /// A base (D167): its hall spot and fruit, by the base's id.
    Base,
    Entity,
    Object,
    /// A mission's saved camera (`mission.cameras`), by id.
    Camera,
}

fn read(bytes: &[u8], i: usize) -> f32 {
    f32::from_le_bytes([
        bytes[i * 4],
        bytes[i * 4 + 1],
        bytes[i * 4 + 2],
        bytes[i * 4 + 3],
    ])
}

/// The ground height at world (`x`, `z`), bilinear between vertices, with the map's
/// sculpted shape (D122) bilinear between its shape corners, as the block view draws it.
pub fn ground_at(map: &UtcMap, x: f32, z: f32) -> f32 {
    level_ground_at(map, x, z) + shape_at(map, x, z)
}

/// How far the map's sculpted shape lifts the ground at world (`x`, `z`), metres:
/// bilinear between its shape corners (0 without a shape).
pub fn shape_at(map: &UtcMap, x: f32, z: f32) -> f32 {
    let terrain = &map.authoring.terrain;
    let Some(shape) = &terrain.shape else {
        return 0.0;
    };
    let n = canopy_content::map::shape::corners(terrain.size) as i64;
    let bytes = &shape.0;
    if bytes.len() != (n * n * 2) as usize {
        return 0.0;
    }
    let b = canopy_content::map::shape::SHAPE_STEP as f32;
    let (fx, fz) = ((x + MAP_HALO as f32) / b, (z + MAP_HALO as f32) / b);
    let (i, j) = (fx.floor() as i64, fz.floor() as i64);
    let (u, v) = (fx - i as f32, fz - j as f32);
    let at = |i: i64, j: i64| {
        let k = ((j.clamp(0, n - 1) * n + i.clamp(0, n - 1)) * 2) as usize;
        f32::from(i16::from_le_bytes([bytes[k], bytes[k + 1]]))
    };
    let cm = (at(i, j) * (1.0 - u) + at(i + 1, j) * u) * (1.0 - v)
        + (at(i, j + 1) * (1.0 - u) + at(i + 1, j + 1) * u) * v;
    cm / 100.0
}

/// The ground height the blocks' levels make at world (`x`, `z`), bilinear between
/// vertices (the simulation's ground).
pub fn level_ground_at(map: &UtcMap, x: f32, z: f32) -> f32 {
    let side = map.authoring.terrain.vertices() as i64;
    let bytes = &map.authoring.terrain.heights.0;
    let (vx, vz) = (x + MAP_HALO as f32, z + MAP_HALO as f32);
    let (ix, iz) = (vx.floor() as i64, vz.floor() as i64);
    let (fx, fz) = (vx - ix as f32, vz - iz as f32);
    let at = |x: i64, z: i64| {
        let (x, z) = (x.clamp(0, side - 1), z.clamp(0, side - 1));
        read(bytes, (z * side + x) as usize)
    };
    let top = at(ix, iz) * (1.0 - fx) + at(ix + 1, iz) * fx;
    let bottom = at(ix, iz + 1) * (1.0 - fx) + at(ix + 1, iz + 1) * fx;
    top * (1.0 - fz) + bottom * fz
}

/// A small deterministic hash in 0–1.
fn noise(a: i64, b: i64, salt: u64) -> f32 {
    let mut x = (a as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (b as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ salt.wrapping_mul(0x1656_67b1_9e37_79f9);
    x ^= x >> 31;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    (x & 0xffff) as f32 / 65535.0
}

/// The next free id `prefix<n>` among `taken`.
fn next_id(prefix: &str, taken: impl Iterator<Item = String>) -> u64 {
    taken
        .filter_map(|id| {
            id.strip_prefix(prefix)?
                .split('.')
                .next()?
                .parse::<u64>()
                .ok()
        })
        .max()
        .map_or(0, |n| n + 1)
}

/// The scenery the tree brush can plant: the package's trees, harvestable or (D62: trees
/// are no resource in the base game) foliage tree models whose trunks close the ground.
pub fn tree_kinds(content: &Content) -> Vec<String> {
    use canopy_content::assets::{SceneryCategory, landscape::AssetKind};
    canopy_content::assets::scenery(&content.manifest)
        .filter(|s| {
            content.landscape.iter().any(|a| {
                a.scenery
                    .as_ref()
                    .is_some_and(|i| i.as_str() == s.id.as_str())
                    && (a.harvesting.is_some()
                        || (a.kind == AssetKind::Tree
                            && s.category == SceneryCategory::Foliage
                            && (s.blocker.is_some() || s.blockers.is_some())))
            })
        })
        .map(|s| s.id.to_string())
        .collect()
}

/// The scenery the props brush can scatter: decoration that is no tree, no bridge deck and
/// not retired, and blocks nothing.
pub fn prop_kinds(content: &Content) -> Vec<String> {
    let trees = tree_kinds(content);
    canopy_content::assets::scenery(&content.manifest)
        .filter(|s| {
            s.deck.is_none()
                && s.blocker.is_none()
                && s.blockers.is_none()
                && s.editor_hidden != Some(true)
                && !s.id.as_str().contains("missing")
                && !trees.iter().any(|t| t == s.id.as_str())
        })
        .map(|s| s.id.to_string())
        .collect()
}

/// A camp the gallery offers: a leader and its followers, whose levels add up to its
/// tier's range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Composition {
    pub tier: Tier,
    pub leader: String,
    pub follower: String,
    /// Followers with the leader.
    pub followers: u8,
}

impl Composition {
    /// Its creeps' definitions, the leader first.
    pub fn members(&self) -> Vec<&str> {
        std::iter::once(self.leader.as_str())
            .chain(std::iter::repeat_n(
                self.follower.as_str(),
                self.followers as usize,
            ))
            .collect()
    }
}

/// The creeps that defend camps, by level (weakest first), with their levels.
fn creeps(content: &Content) -> Vec<(&str, u32)> {
    let mut creeps: Vec<(&str, u32)> = content
        .definitions
        .iter()
        .filter(|d| d.kind == Kind::Unit && d.behaviors.camp_defense.is_some())
        .map(|d| (d.id.as_str(), d.level.unwrap_or(1).max(1)))
        .collect();
    creeps.sort_by_key(|c| (c.1, c.0));
    creeps
}

/// The camps the content offers, by tier: each creep strong enough to lead a camp of the
/// tier (above a quarter of its most levels, at most half of them) with one kind of
/// follower, as many of them (one to four) as bring the camp into the tier's range. The
/// follower is the leader's level or lower, picked by the leader so camps differ.
pub fn compositions(content: &Content) -> Vec<Composition> {
    let creeps = creeps(content);
    let mut out = Vec::new();
    for tier in Tier::ALL {
        let (low, high) = tier.levels();
        let mut leaders: Vec<&(&str, u32)> = creeps
            .iter()
            .filter(|c| c.1 * 4 > high && c.1 <= high / 2 + 1)
            .collect();
        leaders.sort_by_key(|c| (std::cmp::Reverse(c.1), c.0));
        for &&(leader, level) in &leaders {
            // Followers that bring the camp into range with one to four of them.
            let fits: Vec<(&str, u32)> = creeps
                .iter()
                .filter(|c| c.1 <= level)
                .filter_map(|&(id, l)| {
                    let n = low.saturating_sub(level).div_ceil(l).max(1);
                    (n <= 4 && level + n * l <= high).then_some((id, n))
                })
                .collect();
            if fits.is_empty() {
                continue;
            }
            let seed = leader
                .bytes()
                .fold(tier as i64, |h, b| h.wrapping_mul(31) + i64::from(b));
            let pick = (noise(seed, i64::from(level), 7) * fits.len() as f32) as usize % fits.len();
            let (follower, n) = fits[pick];
            out.push(Composition {
                tier,
                leader: leader.to_string(),
                follower: follower.to_string(),
                followers: n as u8,
            });
        }
    }
    out
}

/// A creep camp of `tier` at world (`cx`, `cz`): creeps (units that defend camps)
/// whose levels add up to the tier's range, picked by the place for variety.
pub fn camp(map: &UtcMap, content: &Content, cx: f64, cz: f64, tier: Tier) -> (Vec<Value>, Value) {
    let creeps = creeps(content);
    let (low, high) = tier.levels();
    // Seeded by the distance from the middle along each axis, the same for a camp and its
    // mirror in any symmetry, so mirrored camps hold the same creeps.
    let middle = f64::from(map.size) / 2.0;
    let seed = ((cx - middle).abs() as i64) * 31 + (cz - middle).abs() as i64;
    // A leader as strong as the tier allows, then followers of its level or lower.
    let leaders: Vec<&(&str, u32)> = creeps.iter().filter(|c| c.1 <= high / 2 + 1).collect();
    let mut members: Vec<&str> = Vec::new();
    let mut total = 0;
    if let Some(leader) = leaders
        .iter()
        .rev()
        .nth((noise(seed, 1, 3) * leaders.len().min(4) as f32) as usize % leaders.len().max(1))
    {
        members.push(leader.0);
        total += leader.1;
        let followers: Vec<&(&str, u32)> = creeps.iter().filter(|c| c.1 <= leader.1).collect();
        let follower =
            followers[(noise(seed, 2, 5) * followers.len() as f32) as usize % followers.len()];
        while total < low && members.len() < 5 {
            let pick = if total + follower.1 <= high {
                follower
            } else {
                &creeps[0]
            };
            members.push(pick.0);
            total += pick.1;
        }
    }
    camp_of(map, content, cx, cz, tier, &members)
}

/// A camp of `members` (definitions, the leader first) with `tier`'s loot at world
/// (`cx`, `cz`), its creeps on a ring round its home.
pub fn camp_of(
    map: &UtcMap,
    content: &Content,
    cx: f64,
    cz: f64,
    tier: Tier,
    members: &[&str],
) -> (Vec<Value>, Value) {
    let n = next_id("camp.", map.camps.iter().map(|c| c.id.clone()));
    let id = format!("camp.{n}");
    let count = members.len().max(1) as f64;
    // On a ring wide enough that neighbours' bodies stay apart (positions round to cells).
    let widest = members
        .iter()
        .filter_map(|m| content.definition(m).and_then(|d| d.dimensions.as_ref()))
        .map(|d| d.radius)
        .fold(0.25, f64::max);
    let ring = (widest + 0.4) / (std::f64::consts::PI / count).sin();
    let entities: Vec<Value> = members
        .iter()
        .enumerate()
        .map(|(k, definition)| {
            let angle = k as f64 / count * std::f64::consts::TAU;
            let r = if members.len() == 1 { 0.0 } else { ring };
            json!({
                "definition": definition,
                "id": format!("{id}/{}", k + 1),
                "owner": "none",
                "position": {"x": (cx + angle.cos() * r).round(), "y": (cz + angle.sin() * r).round()},
                "rotation": (angle.to_degrees() + 180.0).rem_euclid(360.0).round(),
            })
        })
        .collect();
    let pool = content
        .rules
        .loot_pools
        .keys()
        .find(|p| p.as_str().ends_with(tier.name()))
        .or_else(|| content.rules.loot_pools.keys().next())
        .map(|p| p.to_string());
    let mut camp = json!({
        "aggression": "players",
        "aggroRange": 4,
        "home": {"x": cx.round(), "y": cz.round()},
        "id": id,
        "leash": 9,
        "members": entities.iter().map(|e| e["id"].clone()).collect::<Vec<_>>(),
    });
    if let Some(pool) = pool {
        camp["lootPool"] = json!(pool);
    }
    (entities, camp)
}

/// A start position on the hall's lattice (its 10-cell footprint's corner on the 2-cell
/// building grid anchored at -0.5).
pub fn start_position(x: f64, z: f64) -> (f64, f64) {
    let snap = |v: f64| ((v - 0.5) / 2.0).round() * 2.0 + 0.5;
    (snap(x), snap(z))
}

/// The quarter turn (degrees) that points the door of building `fort` standing at world
/// (`x`, `z`) most nearly at the middle of a map of `size`.
pub fn facing_middle(content: &Content, fort: &str, x: f64, z: f64, size: u32) -> u32 {
    let Some((ox, oy)) = content
        .definition(fort)
        .and_then(|d| d.entrance.as_ref())
        .map(|e| (e.x, e.y))
    else {
        return 0;
    };
    let middle = f64::from(size) / 2.0;
    let (dx, dz) = (middle - x, middle - z);
    // The simulation's quarter turns (`economy::sites::entrance`).
    [(0, ox, oy), (90, oy, -ox), (180, -ox, -oy), (270, -oy, ox)]
        .into_iter()
        .max_by(|a, b| (a.1 * dx + a.2 * dz).total_cmp(&(b.1 * dx + b.2 * dz)))
        .map_or(0, |(r, _, _)| r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_snap_to_the_hall_lattice() {
        assert_eq!(start_position(117.0, 226.4), (116.5, 226.5));
        assert_eq!(start_position(500.0, 500.0), (500.5, 500.5));
    }
}
