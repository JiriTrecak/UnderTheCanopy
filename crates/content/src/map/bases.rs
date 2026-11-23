//! Bases (D167): a map's starts and its Nectar, placed as one object each. A base is a hall
//! spot (the main hall's footprint on the building lattice) and a fruit site at a fixed gap
//! from it, turned so its gnaw spots face the hall. A **main base** belongs to a player:
//! the game puts that player's starting hall and workers on its hall spot. An
//! **expansion** is nobody's: its hall spot is where a player would build.
//!
//! In map.json a map lists its `bases`; loading turns each into what the rest of the game
//! reads: a main base's player start ([`super::PlayerStart`]) and every base's fruit site
//! (a [`Placement`] whose id is the base's). Writing a map leaves those out again
//! ([`super::UtcMap::authored`]).

use crate::placement::{InitialConstruction, InitialState, Owner, Placement, Point};
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

/// Cells across a hall spot: the main hall's footprint.
pub const HALL_SPOT: f64 = 10.0;
/// Cells across a fruit site's footprint (its round blocker is the disc inside it).
pub const FRUIT_SITE: f64 = 6.0;
/// Cells of open ground between a hall's edge and a fruit's, straight out: the closest a
/// Nectar drop-off may stand to a fruit, and where every base's hall spot stands (D167).
/// Fixed by design, the same for every fruit everywhere: it sets the walk a load takes,
/// and the shipped gnaw spots are timed to it (the two in front saturate with two workers,
/// the two on the flanks with three: ten a fruit). A multiple of the building lattice's 2
/// cells.
pub const BASE_GAP: f64 = 6.0;

/// The least distance in cells between a fruit's middle and the middle of a Nectar
/// drop-off `drop_off` cells across (its footprint's larger side) next to a fruit
/// `fruit` cells across (D167): their half widths and [`BASE_GAP`]. Measured as a straight
/// line between middles, so a hall spot straight out stands exactly at it and one on a
/// diagonal (the lattice step nearest the straight walk) just beyond it.
pub fn least_reach(fruit: f64, drop_off: f64) -> f64 {
    fruit / 2.0 + BASE_GAP + drop_off / 2.0
}

/// Whether a Nectar drop-off `drop_off` cells across with its middle `dx`, `dz` cells from
/// a fruit's middle stands closer than [`least_reach`] (D167). Plain arithmetic, so the
/// simulation may use it (D4).
pub fn too_near_fruit(dx: f64, dz: f64, fruit: f64, drop_off: f64) -> bool {
    let reach = least_reach(fruit, drop_off);
    dx * dx + dz * dz < reach * reach - 1e-6
}
/// Metres across a base's decal: a little wider than the hall spot, so the pad shows
/// round the hall standing on it.
pub const DECAL_SIZE: f64 = 13.0;
/// Most main bases a map may have (the game's player limit).
pub const MOST_MAIN_BASES: usize = crate::placement::MAX_PLAYERS as usize;

/// Which side of its hall spot a base's fruit sits on: eight directions, north towards
/// z = 0 (as ramps fall).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Turn {
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
    Nw,
}

impl Turn {
    pub const ALL: [Turn; 8] = [
        Turn::N,
        Turn::Ne,
        Turn::E,
        Turn::Se,
        Turn::S,
        Turn::Sw,
        Turn::W,
        Turn::Nw,
    ];

    /// 0 (north) to 7 (north-west), clockwise.
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL[index % 8]
    }

    pub fn name(self) -> &'static str {
        ["n", "ne", "e", "se", "s", "sw", "w", "nw"][self.index()]
    }

    /// The next direction clockwise (`steps` eighths; negative turns back).
    pub fn turned(self, steps: i32) -> Self {
        Self::from_index((self.index() as i32 + steps).rem_euclid(8) as usize)
    }

    /// The unit step towards the fruit in whole cells: (x, z), each -1, 0 or 1.
    pub fn step(self) -> (i32, i32) {
        [
            (0, -1),
            (1, -1),
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
        ][self.index()]
    }

    pub fn diagonal(self) -> bool {
        self.index() % 2 == 1
    }

    /// The fruit's middle from the hall spot's, in cells: [`BASE_GAP`] between their edges
    /// straight out; on a diagonal the nearest lattice offset that keeps about the same
    /// walk from the hall's corner to the fruit's disc, never closer than
    /// [`least_reach`].
    pub fn offset(self) -> (f64, f64) {
        let reach = if self.diagonal() {
            let ideal = HALL_SPOT / 2.0 + (BASE_GAP + FRUIT_SITE / 2.0) / std::f64::consts::SQRT_2;
            let mut step = (ideal / 2.0).round() * 2.0;
            while too_near_fruit(step, step, FRUIT_SITE, HALL_SPOT) {
                step += 2.0;
            }
            step
        } else {
            HALL_SPOT / 2.0 + BASE_GAP + FRUIT_SITE / 2.0
        };
        let (x, z) = self.step();
        (f64::from(x) * reach, f64::from(z) * reach)
    }

    /// The fruit site's rotation in degrees: its gnaw spots (its +y side at rotation 0)
    /// face the hall.
    pub fn fruit_rotation(self) -> f64 {
        ((8 - self.index()) % 8) as f64 * 45.0
    }

    /// The hall's rotation in degrees (quarter turns): its door faces the fruit, or on a
    /// diagonal the side clockwise after it.
    pub fn hall_rotation(self) -> u32 {
        let cardinal = self.index().div_ceil(2) % 4; // n, e, s, w
        [180, 90, 0, 270][cardinal]
    }
}

/// Main base or expansion.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum BaseKind {
    /// A player's start.
    Main,
    /// Nobody's: a place to build another hall.
    Expansion,
}

/// A ground detail drawn under a base's hall spot (D167): a piece of one of the biome's
/// detail sets (`landscape/details/<set>.json`, D133), sized to the hall spot and turned
/// with the base. Shown only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BaseDecal {
    pub set: String,
    pub piece: String,
}

/// One base of a map.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Base {
    /// Unique among the map's placements: its fruit site's placement id.
    pub id: String,
    pub kind: BaseKind,
    /// A main base's player, 1 to 32; an expansion has none.
    pub player: Option<u8>,
    /// The hall spot's middle in cells, on the building lattice.
    pub x: f64,
    pub z: f64,
    /// Which side of the hall the fruit sits on.
    pub turn: Turn,
    /// The fruit site: a definition with gnaw spots (`harvesting.spots`).
    pub fruit: crate::Id,
    /// Nectar it holds; the fruit kind's `yield` when absent.
    pub nectar: Option<u32>,
    /// The ground detail under its hall spot; none when absent.
    pub decal: Option<BaseDecal>,
    /// A main base's lobby team (1 to 4), locked; the lobby's choice when absent (D198).
    pub team: Option<u8>,
    /// The map editor's Lock (D175): a click there passes over it. Nothing else reads it.
    pub locked: Option<bool>,
}

impl Base {
    /// The fruit site's middle in cells.
    pub fn fruit_at(&self) -> (f64, f64) {
        let (dx, dz) = self.turn.offset();
        (self.x + dx, self.z + dz)
    }

    /// Its decal as a ground detail: at the hall spot's middle, [`DECAL_SIZE`] across,
    /// turned with the base (shown only).
    pub fn decal_detail(&self) -> Option<super::Detail> {
        let decal = self.decal.as_ref()?;
        Some(super::Detail {
            set: decal.set.clone(),
            piece: decal.piece.clone(),
            x: self.x,
            z: self.z,
            yaw: self.turn.fruit_rotation().to_radians(),
            size: DECAL_SIZE,
            patch: None,
        })
    }

    /// The owner of a main base's start.
    pub fn owner(&self) -> Owner {
        match (self.kind, self.player) {
            (BaseKind::Main, Some(p)) => Owner::Player(p.saturating_sub(1)),
            _ => Owner::Nobody,
        }
    }

    /// The player start a main base gives its player.
    pub fn start(&self) -> Option<super::PlayerStart> {
        let player = self.player.filter(|_| self.kind == BaseKind::Main)?;
        Some(super::PlayerStart {
            player,
            x: self.x,
            z: self.z,
            rotation: Some(self.turn.hall_rotation()),
            setup: String::new(),
            main_fort: format!("start.player.{player}/main-fort"),
            team: self.team,
        })
    }

    /// Its fruit site as a placement (owned by nobody, complete, holding its Nectar).
    pub fn fruit_placement(&self) -> Placement {
        let (x, y) = self.fruit_at();
        Placement {
            activation: None,
            id: self.id.clone(),
            map_knowledge: None,
            definition: self.fruit.clone(),
            position: Point {
                x,
                y,
                surface: None,
            },
            rotation: self.turn.fruit_rotation(),
            owner: Owner::Nobody,
            initial_state: Some(InitialState {
                construction: Some(InitialConstruction::Complete),
                amount: self.nectar,
                ..InitialState::default()
            }),
            appearance: None,
            locked: None,
            vital: None,
        }
    }

    /// The cells (x, z) of open ground the base keeps between its hall spot and its fruit
    /// (D167): every cell whose middle lies within half a fruit's width of the line between
    /// their middles, outside the hall spot's square and the fruit's disc.
    pub fn lane(&self) -> Vec<(i64, i64)> {
        let (fx, fz) = self.fruit_at();
        let (hx, hz) = (self.x, self.z);
        let reach = FRUIT_SITE / 2.0;
        let (dx, dz) = (fx - hx, fz - hz);
        let length2 = dx * dx + dz * dz;
        let half = HALL_SPOT / 2.0;
        let mut out = Vec::new();
        let (x0, x1) = (hx.min(fx) - reach, hx.max(fx) + reach);
        let (z0, z1) = (hz.min(fz) - reach, hz.max(fz) + reach);
        for z in z0.floor() as i64..=z1.ceil() as i64 {
            for x in x0.floor() as i64..=x1.ceil() as i64 {
                let (px, pz) = (x as f64, z as f64);
                let t = (((px - hx) * dx + (pz - hz) * dz) / length2).clamp(0.0, 1.0);
                let (qx, qz) = (hx + t * dx - px, hz + t * dz - pz);
                if qx * qx + qz * qz > reach * reach {
                    continue;
                }
                let in_hall = (px - hx).abs() < half && (pz - hz).abs() < half;
                let (rx, rz) = ((px - fx) / reach, (pz - fz) / reach);
                let in_fruit = rx * rx + rz * rz <= 1.0;
                if !in_hall && !in_fruit {
                    out.push((x, z));
                }
            }
        }
        out
    }
}

/// Whether `building` takes in a good gathered from fruit kind `fruit` (a drop-off whose
/// storage accepts it), so it keeps [`least_reach`] from such fruit (D167).
pub fn drop_off_for(
    content: &crate::Content,
    building: &crate::game::Definition,
    fruit: &str,
) -> bool {
    building
        .behaviors
        .storage
        .as_ref()
        .filter(|s| s.dropoff == Some(true))
        .is_some_and(|s| {
            s.accepts.iter().any(|good| {
                content
                    .definition(good.as_str())
                    .and_then(|g| g.creation.as_ref())
                    .is_some_and(|c| c.harvested_from(fruit))
            })
        })
}

/// A footprint's larger side in cells (none: 0).
pub fn across(d: &crate::game::Definition) -> f64 {
    d.footprint
        .as_ref()
        .map_or(0.0, |f| f64::from(f.width.max(f.depth)))
}

/// Whether a definition is a fruit site (a fruit kind a base may hold): a harvested
/// resource with gnaw spots.
pub fn fruit_site(d: &crate::game::Definition) -> bool {
    d.harvesting.as_ref().is_some_and(|h| !h.spots.is_empty())
}

/// The fruit kinds of `content` (the editor's choice for a base): first the kinds a good's
/// harvest names as its main `source` (the default for new bases), then the rest, each in
/// id order.
pub fn fruit_kinds(content: &crate::Content) -> Vec<&crate::game::Definition> {
    let main = |d: &crate::game::Definition| {
        content.definitions.iter().any(|g| {
            matches!(&g.creation, Some(crate::game::Creation::Harvest { source, .. }) if *source == d.id)
        })
    };
    let mut kinds: Vec<&crate::game::Definition> = content
        .definitions
        .iter()
        .filter(|d| fruit_site(d))
        .collect();
    kinds.sort_by_key(|d| !main(d));
    kinds
}

/// Whether a hall spot's middle lies on the building lattice (its edges at -0.5 + 2k).
pub fn on_lattice(x: f64, z: f64) -> bool {
    let edge = |c: f64| ((c - HALL_SPOT / 2.0 + 0.5) / 2.0).fract() == 0.0;
    edge(x) && edge(z)
}

/// The nearest lattice middle for a hall spot near (`x`, `z`).
pub fn snap(x: f64, z: f64) -> (f64, f64) {
    let one = |c: f64| ((c - HALL_SPOT / 2.0 + 0.5) / 2.0).round() * 2.0 + HALL_SPOT / 2.0 - 0.5;
    (one(x), one(z))
}
