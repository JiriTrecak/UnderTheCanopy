//! The Scatter brush (D164): lays a scatter set's scenery along a stroke at a density,
//! instead of piece by piece, and takes the set's pieces away again (Shift).
//!
//! What it lays is ordinary scenery (`scenery.json` objects), each turned any way and
//! scaled within the set's range, so Select picks, moves and deletes them like any other.
//! A piece keeps its distance from the set's other pieces (by its footprint), stays out
//! of other scenery's blockers, off ramps, hills, cliff faces, rock, water and ice (a set
//! that says `onClosed` dresses rock and ice too, never water or the void), and never
//! across the edge between play and the forest-floor frame (which it dresses), and clear
//! of starts, buildings, units and camps. A piece with its own `scale` range is laid
//! within it, the others within the set's (a brush's own range overrides both). **Edge modes** keep it within a
//! few cells of a cliff's rim, a cliff's foot or a bank, so a stroke dresses an edge.
//!
//! One function lays for the view and for MCP (`map_scatter`), from the stroke and a
//! seed alone: the same stroke lays the same pieces. A stroke is one undo step: the
//! map's `scenery.json` objects, the untouched ones exactly as they were.

use crate::document::Command;
use crate::map::Session;
use crate::tabs::Edit;
use canopy_content::Content;
use canopy_content::assets::package::SceneryDefinition;
use canopy_content::assets::{Blocker, BlockerShape};
use canopy_content::map::blocks::{BlockKind, Blocks};
use canopy_content::map::{MAP_HALO, UtcMap};
use canopy_content::scatter::ScatterSet;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{PI, TAU};

/// The widest brush, metres.
pub const WIDEST: f32 = 32.0;
/// How near two pieces may lie, as a share of their footprints together: they touch but
/// do not sit in each other.
const SPACING: f32 = 0.85;
/// How far starts keep pieces off, cells round the start: its hall, mine and workers.
const START_CLEAR: f32 = 16.0;
/// How far pieces keep from a building's or unit's footprint, cells.
const ENTITY_CLEAR: f32 = 1.5;
/// The farthest an edge mode reaches, cells.
pub const REACH_MOST: f32 = 8.0;

/// Where a stroke lays its pieces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Anywhere under the brush.
    #[default]
    Area,
    /// Within reach of a cliff's top edge, on the upper side.
    Rim,
    /// Within reach of a cliff's foot, on the lower side.
    Foot,
    /// Within reach of water, on the bank.
    Bank,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Area, Mode::Rim, Mode::Foot, Mode::Bank];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Area => "Area",
            Mode::Rim => "Rim",
            Mode::Foot => "Foot",
            Mode::Bank => "Bank",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(name))
    }

    /// Whether it keeps to an edge.
    pub fn edge(self) -> bool {
        matches!(self, Mode::Rim | Mode::Foot | Mode::Bank)
    }
}

/// The Scatter brush as the panel sets it.
#[derive(Debug, Clone)]
pub struct Brush {
    /// The set it lays (a scatter set's id); none chosen: the first.
    pub set: String,
    /// Metres.
    pub radius: f32,
    /// How much of the ground under the brush the pieces' footprints cover, 0–1.
    pub density: f32,
    /// Where it lays.
    pub mode: Mode,
    /// How far from the edge an edge mode lays, cells.
    pub reach: f32,
    /// The scale range, against the set's own (none: the set's).
    pub scale: Option<[f32; 2]>,
    /// What the next stroke's chances come from; each stroke takes the next.
    pub seed: u64,
    /// The stroke under way, as the view last showed it: its points and what it lays.
    pub preview: Option<(usize, bool, Vec<[f32; 3]>)>,
    /// The last stroke's count, for the panel.
    pub note: Option<String>,
    /// The sets the panel offers, and the content they were read from.
    pub sets: Vec<SetInfo>,
    pub sets_source: usize,
}

/// A set as the panel offers it.
#[derive(Debug, Clone, PartialEq)]
pub struct SetInfo {
    pub id: String,
    pub name: String,
    /// Its pieces' scenery names, for the panel.
    pub pieces: Vec<String>,
    /// Its pieces' scenery ids and weights, for their pictures.
    pub scenery: Vec<(String, f64)>,
}

/// The sets of `content` as the panel offers them.
pub fn infos(content: &Content) -> Vec<SetInfo> {
    content
        .scatter
        .values()
        .map(|set| {
            let scenery = |id: &str| content.scenery.iter().find(|s| s.id.as_str() == id);
            SetInfo {
                id: set.id.clone(),
                name: set.name.clone(),
                pieces: set
                    .pieces
                    .iter()
                    .map(|p| scenery(&p.scenery).map_or(p.scenery.clone(), |s| s.name.clone()))
                    .collect(),
                scenery: set
                    .pieces
                    .iter()
                    .map(|p| (p.scenery.clone(), p.weight.unwrap_or(1.0)))
                    .collect(),
            }
        })
        .collect()
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            set: String::new(),
            radius: 6.0,
            density: 0.5,
            mode: Mode::Area,
            reach: 3.0,
            scale: None,
            seed: 1,
            preview: None,
            note: None,
            sets: Vec::new(),
            sets_source: 0,
        }
    }
}

impl Brush {
    /// The set it lays among `sets`: the chosen one, or the first.
    pub fn set<'a>(&self, sets: &'a BTreeMap<String, ScatterSet>) -> Option<&'a ScatterSet> {
        sets.get(&self.set).or_else(|| sets.values().next())
    }
}

/// One kind of piece a stroke lays.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub scenery: String,
    pub weight: f32,
    /// How far others keep from its middle at scale 1, metres.
    pub radius: f32,
    /// The scale range it is laid at: the brush's when it sets one, else the piece's own,
    /// else the set's.
    pub scale: [f32; 2],
}

/// What a stroke lays, resolved against the content.
#[derive(Debug, Clone, PartialEq)]
pub struct Lay {
    pub pieces: Vec<Piece>,
    pub scale: [f32; 2],
    pub radius: f32,
    pub density: f32,
    pub mode: Mode,
    pub reach: f32,
    pub seed: u64,
    /// The set lays on closed ground (rock, the frame) too (`onClosed`).
    pub on_closed: bool,
}

impl Lay {
    /// What `brush` lays of `set`; an error names what the content lacks.
    pub fn of(brush: &Brush, set: &ScatterSet, content: &Content) -> Result<Self, String> {
        let ordered = |s: [f32; 2]| {
            let s = s.map(|v| v.clamp(0.05, 100.0));
            [s[0].min(s[1]), s[0].max(s[1])]
        };
        let mut pieces = Vec::new();
        for p in &set.pieces {
            let scenery = content
                .scenery
                .iter()
                .find(|s| s.id.as_str() == p.scenery)
                .ok_or_else(|| format!("{}: no scenery {}", set.id, p.scenery))?;
            let reach = canopy_content::scatter::reach(scenery);
            let [low, high] = p.scale_in(set);
            pieces.push(Piece {
                scenery: p.scenery.clone(),
                weight: p.weight() as f32,
                radius: p.radius.unwrap_or(reach) as f32,
                scale: ordered(brush.scale.unwrap_or([low as f32, high as f32])),
            });
        }
        let [low, high] = set.scale();
        Ok(Self {
            pieces,
            scale: ordered(brush.scale.unwrap_or([low as f32, high as f32])),
            radius: brush.radius.clamp(0.5, WIDEST),
            density: brush.density.clamp(0.0, 1.0),
            mode: brush.mode,
            reach: brush.reach.clamp(1.0, REACH_MOST),
            seed: brush.seed,
            on_closed: set.on_closed(),
        })
    }

    /// The scenery ids it lays.
    fn ids(&self) -> impl Iterator<Item = &str> {
        self.pieces.iter().map(|p| p.scenery.as_str())
    }
}

/// A piece a stroke lays: its scenery, middle (world cells), turn (radians) and scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Laid {
    pub scenery: String,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub scale: f32,
}

/// What the ground is at a point, for laying.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    /// Open ground at a level.
    Open(u8),
    /// Shallow or deep water at a level.
    Water(u8),
    /// Forest floor: the impassable frame, dressed like open ground but never mixed with
    /// it under one piece, so nothing laid there reaches into play.
    Frame(u8),
    /// Rock or ice: closed to pieces, a level for edges.
    Closed(u8),
    /// A ramp, a hill: no piece, no edge.
    Sloped,
    /// The void: lower than any level.
    Void,
    /// Off the map.
    Off,
}

/// Another piece of scenery's blockers where it stands: what pieces keep out of.
#[derive(Debug, Clone)]
struct Standing {
    x: f32,
    z: f32,
    yaw: f32,
    scale: f32,
    blockers: Vec<Blocker>,
}

impl Standing {
    /// Whether world (`x`, `z`) lies in one of its blockers.
    fn covers(&self, x: f32, z: f32) -> bool {
        let (c, s) = (self.yaw.cos(), self.yaw.sin());
        let (dx, dz) = (x - self.x, z - self.z);
        // Back into the model's own metres (`Ry(yaw)`, then the scale).
        let lx = (c * dx - s * dz) / self.scale.max(1e-3);
        let lz = (s * dx + c * dz) / self.scale.max(1e-3);
        self.blockers.iter().any(|b| {
            let byaw = b.yaw.unwrap_or(0.0) as f32;
            let (bc, bs) = (byaw.cos(), byaw.sin());
            let (ax, az) = (
                lx - b.x.unwrap_or(0.0) as f32,
                lz - b.z.unwrap_or(0.0) as f32,
            );
            let (px, pz) = (bc * ax - bs * az, bs * ax + bc * az);
            let (hw, hd) = (b.width as f32 / 2.0, b.depth as f32 / 2.0);
            match b.shape {
                Some(BlockerShape::Ellipse) => {
                    (px / hw.max(1e-3)).powi(2) + (pz / hd.max(1e-3)).powi(2) <= 1.0
                }
                None => px.abs() <= hw && pz.abs() <= hd,
            }
        })
    }
}

/// The map as a stroke lays on it: its blocks and ramps, what plays on it, and the
/// scenery standing there.
pub struct Ground {
    size: u32,
    blocks: Blocks,
    ramps: Vec<canopy_content::map::ramp::Laid>,
    /// Circles pieces keep out of: starts, entities (x, z, radius).
    kept: Vec<[f32; 3]>,
    standing: Vec<Standing>,
    /// Pieces of every set already there, by scenery id: their middles and footprints.
    pieces: Vec<(String, f32, f32, f32)>,
}

/// The scenery definitions by id and by model asset (objects name either).
fn definitions(content: &Content) -> HashMap<&str, &SceneryDefinition> {
    let mut out = HashMap::new();
    for s in &content.scenery {
        out.insert(s.model.as_str(), s);
    }
    for s in &content.scenery {
        out.insert(s.id.as_str(), s);
    }
    out
}

impl Ground {
    /// The ground of `map`; `content` gives the scenery's blockers and the start's room.
    pub fn of(map: &UtcMap, content: &Content) -> Result<Self, String> {
        Self::of_where(map, content, |_| true)
    }

    /// [`Ground::of`] with only the scenery `standing` lets through (a patch made again
    /// leaves its own old pieces out, D169).
    pub fn of_where(
        map: &UtcMap,
        content: &Content,
        standing_by: impl Fn(&canopy_content::map::AuthoredObject) -> bool,
    ) -> Result<Self, String> {
        let blocks = Blocks::of(&map.authoring.terrain)
            .ok_or("This map has no blocks")?
            .map_err(|e| e.to_string())?;
        let mut kept: Vec<[f32; 3]> = map
            .player_starts
            .iter()
            .map(|s| [s.x as f32, s.z as f32, START_CLEAR])
            .collect();
        for e in &map.entities {
            let footprint = content
                .definition(e.definition.as_str())
                .and_then(|d| d.footprint.as_ref())
                .map_or(1.0, |f| {
                    (f.width.max(f.depth)) as f32 * std::f32::consts::FRAC_1_SQRT_2
                });
            kept.push([
                e.position.x as f32,
                e.position.y as f32,
                footprint + ENTITY_CLEAR,
            ]);
        }
        let by = definitions(content);
        let mut standing = Vec::new();
        let mut pieces = Vec::new();
        for o in map
            .authoring
            .objects
            .iter()
            .filter(|o| o.visible && standing_by(o))
        {
            let Some(s) = by.get(o.asset.as_str()) else {
                continue;
            };
            let blockers: Vec<Blocker> = s
                .blocker
                .iter()
                .chain(s.blockers.iter().flatten())
                .cloned()
                .collect();
            let reach = canopy_content::scatter::reach(s);
            pieces.push((
                s.id.to_string(),
                o.x as f32,
                o.z as f32,
                (reach * o.scale) as f32,
            ));
            if !blockers.is_empty() {
                standing.push(Standing {
                    x: o.x as f32,
                    z: o.z as f32,
                    yaw: o.yaw as f32,
                    scale: o.scale as f32,
                    blockers,
                });
            }
        }
        Ok(Self::new(map.size, blocks, kept, standing, pieces))
    }

    /// Bare ground of `blocks`: nothing kept off, nothing standing (tests).
    #[cfg(test)]
    pub(crate) fn bare(size: u32, blocks: Blocks) -> Self {
        Self::new(size, blocks, Vec::new(), Vec::new(), Vec::new())
    }

    fn new(
        size: u32,
        blocks: Blocks,
        kept: Vec<[f32; 3]>,
        standing: Vec<Standing>,
        pieces: Vec<(String, f32, f32, f32)>,
    ) -> Self {
        // Every ramp, placed or on an outline (D191).
        let ramps = blocks.laid_ramps();
        Self {
            size,
            blocks,
            ramps,
            kept,
            standing,
            pieces,
        }
    }

    /// What the ground is at world (`x`, `z`).
    fn cell(&self, x: f32, z: f32) -> Cell {
        let size = self.size as f32;
        if !(x >= 0.0 && z >= 0.0 && x < size && z < size) {
            return Cell::Off;
        }
        let halo = MAP_HALO as f32;
        let (fx, fz) = (x + halo, z + halo);
        let block =
            self.blocks
                .sample(fx.floor() as i32, fz.floor() as i32, fx.fract(), fz.fract());
        let on_ramp = self.ramps.iter().any(|r| {
            let (s, t) = r.frame.st(x, z);
            r.cell(s, t) != 0
        });
        if on_ramp {
            return Cell::Sloped;
        }
        match block.kind {
            BlockKind::Ground => Cell::Open(block.level),
            BlockKind::Shallow | BlockKind::Deep => Cell::Water(block.level),
            BlockKind::Wall => Cell::Frame(block.level),
            BlockKind::Rock | BlockKind::Ice => Cell::Closed(block.level),
            BlockKind::Void => Cell::Void,
            BlockKind::Ramp | BlockKind::Slope => Cell::Sloped,
        }
    }

    /// Whether a ground piece reaching `r` may stand at (`x`, `z`) as the Area mode lays
    /// it: one kind of ground and level under its footprint, out of starts, buildings and
    /// other scenery's blockers.
    pub(crate) fn takes(&self, x: f32, z: f32, r: f32) -> bool {
        self.fits_in(Mode::Area, 1.0, false, x, z, r).is_some()
    }

    /// Whether something flat reaching `r` (a ground detail) lies at (`x`, `z`) on one
    /// open or forest-floor ground at one level, off water, ramps and edges.
    pub(crate) fn lies_flat(&self, x: f32, z: f32, r: f32) -> bool {
        let here = self.cell(x, z);
        matches!(here, Cell::Open(_) | Cell::Frame(_))
            && [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)]
                .iter()
                .all(|(dx, dz)| self.cell(x + dx, z + dz) == here)
    }

    /// The pieces standing on the map: scenery id, middle and footprint.
    pub(crate) fn footprints(&self) -> &[(String, f32, f32, f32)] {
        &self.pieces
    }

    /// Whether a piece reaching `r` may lie at (`x`, `z`) for `lay`, and how likely it is
    /// kept there; none where it may not.
    fn fits(&self, lay: &Lay, x: f32, z: f32, r: f32) -> Option<f32> {
        self.fits_in(lay.mode, lay.reach, lay.on_closed, x, z, r)
    }

    /// Whether a piece reaching `r` may lie at (`x`, `z`) in `mode` (`on_closed`: rock
    /// takes it as open ground does), and how likely it is kept there.
    fn fits_in(
        &self,
        mode: Mode,
        reach_cells: f32,
        on_closed: bool,
        x: f32,
        z: f32,
        r: f32,
    ) -> Option<f32> {
        let here = match self.cell(x, z) {
            Cell::Closed(level) if on_closed => Cell::Frame(level),
            cell => cell,
        };
        let cell = |x: f32, z: f32| match self.cell(x, z) {
            Cell::Closed(level) if on_closed => Cell::Frame(level),
            cell => cell,
        };
        // Its footprint lies on the same ground: never over an edge, a ramp or a bank.
        let reach = r * 0.6;
        let around = [(reach, 0.0), (-reach, 0.0), (0.0, reach), (0.0, -reach)];
        if around.iter().any(|(dx, dz)| cell(x + dx, z + dz) != here) {
            return None;
        }
        if self
            .kept
            .iter()
            .any(|k| (k[0] - x).hypot(k[1] - z) < k[2] + r)
        {
            return None;
        }
        if self.standing.iter().any(|s| s.covers(x, z)) {
            return None;
        }
        match (mode, here) {
            (_, Cell::Water(_)) => None,
            (Mode::Area, Cell::Open(_) | Cell::Frame(_)) => Some(1.0),
            (Mode::Rim, Cell::Open(level) | Cell::Frame(level)) => self
                .nearest(x, z, reach_cells, |c| match c {
                    Cell::Open(l) | Cell::Frame(l) | Cell::Water(l) | Cell::Closed(l) => l < level,
                    Cell::Void => true,
                    _ => false,
                })
                .map(|_| 1.0),
            (Mode::Foot, Cell::Open(level) | Cell::Frame(level)) => self
                .nearest(x, z, reach_cells, |c| match c {
                    Cell::Open(l) | Cell::Frame(l) | Cell::Closed(l) => l > level,
                    _ => false,
                })
                .map(|_| 1.0),
            (Mode::Bank, Cell::Open(_) | Cell::Frame(_)) => self
                .nearest(x, z, reach_cells, |c| matches!(c, Cell::Water(_)))
                .map(|_| 1.0),
            _ => None,
        }
    }

    /// The distance to the nearest cell within `reach` of (`x`, `z`) that `wanted`
    /// takes, cell by cell.
    fn nearest(&self, x: f32, z: f32, reach: f32, wanted: impl Fn(Cell) -> bool) -> Option<f32> {
        let n = reach.ceil() as i32;
        let mut best: Option<f32> = None;
        for dz in -n..=n {
            for dx in -n..=n {
                let d = (dx as f32).hypot(dz as f32);
                if d > reach || best.is_some_and(|b| d >= b) {
                    continue;
                }
                let c = self.cell(x + dx as f32, z + dz as f32);
                if c != Cell::Off && wanted(c) {
                    best = Some(d);
                }
            }
        }
        best
    }
}

/// Chances that come the same on every machine (SplitMix64), one stream for each point
/// of a stroke.
pub(crate) struct Chance(u64);

impl Chance {
    pub(crate) fn new(seed: u64, stream: u64) -> Self {
        let mut chance = Chance(seed ^ stream.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        chance.next();
        chance
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// From 0 up to, not including, 1.
    pub(crate) fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Where pieces lie, for keeping new ones off them.
pub(crate) struct Field {
    cell: f32,
    cells: HashMap<(i32, i32), Vec<[f32; 3]>>,
}

impl Field {
    pub(crate) fn new(widest: f32) -> Self {
        Self {
            cell: (2.0 * widest).max(1.0),
            cells: HashMap::new(),
        }
    }

    fn key(&self, x: f32, z: f32) -> (i32, i32) {
        (
            (x / self.cell).floor() as i32,
            (z / self.cell).floor() as i32,
        )
    }

    pub(crate) fn add(&mut self, x: f32, z: f32, r: f32) {
        self.cells
            .entry(self.key(x, z))
            .or_default()
            .push([x, z, r]);
    }

    pub(crate) fn free(&self, x: f32, z: f32, r: f32) -> bool {
        let (cx, cz) = self.key(x, z);
        for dz in -1..=1 {
            for dx in -1..=1 {
                for &[ox, oz, or] in self.cells.get(&(cx + dx, cz + dz)).into_iter().flatten() {
                    let near = SPACING * (r + or);
                    if (ox - x).powi(2) + (oz - z).powi(2) < near * near {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// Lays `lay` along `path` (world cells) on `ground`: over the brush's circle at its
/// first point and over the strip it sweeps to each further one, each point from chances
/// of its own, so a longer path only adds to what a shorter one laid. A piece is left out
/// where the ground refuses it or it would sit in another piece of the set.
#[cfg(test)]
pub fn scatter(ground: &Ground, lay: &Lay, path: &[[f32; 2]]) -> Vec<Laid> {
    scatter_beside(ground, lay, path, &[])
}

/// [`scatter`], keeping off `beside` too (what the stroke's other half laid).
fn scatter_beside(ground: &Ground, lay: &Lay, path: &[[f32; 2]], beside: &[Laid]) -> Vec<Laid> {
    let _span = tracing::info_span!("scatter_lay", points = path.len()).entered();
    let mut out = Vec::new();
    let total: f32 = lay.pieces.iter().map(|p| p.weight).sum();
    if lay.pieces.is_empty() || path.is_empty() || total <= 0.0 {
        return out;
    }
    let widest = lay
        .pieces
        .iter()
        .map(|p| p.radius * p.scale[1])
        .fold(0.0f32, f32::max);
    // The ground a piece covers on average, by weight.
    let area = lay
        .pieces
        .iter()
        .map(|p| p.weight * PI * (p.radius * (p.scale[0] + p.scale[1]) * 0.5).powi(2))
        .sum::<f32>()
        / total;
    let mut field = Field::new(widest);
    let ids: Vec<&str> = lay.ids().collect();
    for (id, x, z, r) in &ground.pieces {
        if ids.contains(&id.as_str()) {
            field.add(*x, *z, *r);
        }
    }
    for l in beside {
        field.add(l.x, l.z, radius_of(lay, l));
    }
    let radius = lay.radius;
    for (i, &[x, z]) in path.iter().enumerate() {
        let mut chance = Chance::new(lay.seed, i as u64);
        let from = (i > 0).then(|| path[i - 1]);
        let along = from.map_or([0.0, 0.0], |f| [x - f[0], z - f[1]]);
        let length = along[0].hypot(along[1]);
        let swept = match from {
            Some(_) => 2.0 * radius * length,
            None => PI * radius * radius,
        };
        let expected = lay.density * swept / area.max(1e-3);
        let count = expected.floor() as usize + usize::from(chance.unit() < expected.fract());
        for _ in 0..count {
            // Every piece takes its six chances whether it stays or not.
            let (a, b, which, size, turn, keep) = (
                chance.unit(),
                chance.unit(),
                chance.unit(),
                chance.unit(),
                chance.unit(),
                chance.unit(),
            );
            let (px, pz) = match from {
                Some(f) => {
                    let across = (b * 2.0 - 1.0) * radius;
                    let (ux, uz) = (along[0] / length.max(1e-3), along[1] / length.max(1e-3));
                    (
                        f[0] + along[0] * a - uz * across,
                        f[1] + along[1] * a + ux * across,
                    )
                }
                None => {
                    let (angle, out) = (a * TAU, radius * b.sqrt());
                    (x + angle.cos() * out, z + angle.sin() * out)
                }
            };
            let mut pick = which * total;
            let piece = lay
                .pieces
                .iter()
                .find(|p| {
                    pick -= p.weight;
                    pick < 0.0
                })
                .unwrap_or(&lay.pieces[lay.pieces.len() - 1]);
            let scale = piece.scale[0] + (piece.scale[1] - piece.scale[0]) * size;
            let r = piece.radius * scale;
            if !field.free(px, pz, r) {
                continue;
            }
            match ground.fits(lay, px, pz, r) {
                Some(kept) if keep < kept => {}
                _ => continue,
            }
            field.add(px, pz, r);
            out.push(Laid {
                scenery: piece.scenery.clone(),
                x: rounded(px),
                z: rounded(pz),
                yaw: rounded(turn * TAU - PI),
                scale: rounded(scale),
            });
        }
    }
    out
}

pub(crate) fn rounded(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// How far (`x`, `z`) is from the line through `path`.
fn distance(path: &[[f32; 2]], x: f32, z: f32) -> f32 {
    let to = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let length = dx * dx + dz * dz;
        let t = if length > 1e-6 {
            (((x - a[0]) * dx + (z - a[1]) * dz) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (x - a[0] - dx * t).hypot(z - a[1] - dz * t)
    };
    match path {
        [] => f32::INFINITY,
        [only] => to(*only, *only),
        _ => path
            .windows(2)
            .map(|w| to(w[0], w[1]))
            .fold(f32::INFINITY, f32::min),
    }
}

/// The ids of the objects of `objects` (`scenery.json`'s) that `lay`'s pieces are and
/// whose middle lies within its radius of `path`.
pub fn erased(
    objects: &[Value],
    lay: &Lay,
    by: &HashMap<&str, &str>,
    path: &[[f32; 2]],
) -> Vec<String> {
    let ids: Vec<&str> = lay.ids().collect();
    objects
        .iter()
        .filter(|o| {
            let asset = o["asset"].as_str().unwrap_or_default();
            let scenery = by.get(asset).copied().unwrap_or(asset);
            let (x, z) = (
                o["x"].as_f64().unwrap_or(0.0),
                o["z"].as_f64().unwrap_or(0.0),
            );
            ids.contains(&scenery) && distance(path, x as f32, z as f32) <= lay.radius
        })
        .filter_map(|o| o["id"].as_str().map(str::to_string))
        .collect()
}

/// What a stroke along `path` does: the pieces it lays, or (`erase`) the ids it takes
/// away; with its mirror's twin from chances of its own.
pub struct Stroke {
    pub laid: Vec<Laid>,
    pub erased: Vec<String>,
}

/// The stroke of `lay` along `path` on the session's map (and its mirror's).
pub fn stroke(
    ground: &Ground,
    objects: &[Value],
    content: &Content,
    lay: &Lay,
    path: &[[f32; 2]],
    erase: bool,
    mirror: impl Fn([f32; 2]) -> Option<[f32; 2]>,
) -> Stroke {
    let by: HashMap<&str, &str> = content
        .scenery
        .iter()
        .flat_map(|s| {
            [
                (s.model.as_str(), s.id.as_str()),
                (s.id.as_str(), s.id.as_str()),
            ]
        })
        .collect();
    let twin: Option<Vec<[f32; 2]>> = path.iter().map(|p| mirror(*p)).collect();
    let mut out = Stroke {
        laid: Vec::new(),
        erased: Vec::new(),
    };
    let strokes = [
        (Some(path.to_vec()), lay.seed),
        (twin, lay.seed ^ 0x5DEE_CE66),
    ];
    for (path, seed) in strokes {
        let Some(path) = path.filter(|p| !p.is_empty()) else {
            continue;
        };
        if erase {
            for id in erased(objects, lay, &by, &path) {
                if !out.erased.contains(&id) {
                    out.erased.push(id);
                }
            }
        } else {
            let lay = Lay {
                seed,
                ..lay.clone()
            };
            // The twin keeps off what the stroke itself laid.
            let laid = scatter_beside(ground, &lay, &path, &out.laid);
            out.laid.extend(laid);
        }
    }
    out
}

/// A laid piece's footprint.
fn radius_of(lay: &Lay, laid: &Laid) -> f32 {
    lay.pieces
        .iter()
        .find(|p| p.scenery == laid.scenery)
        .map_or(1.0, |p| p.radius)
        * laid.scale
}

/// The map's objects after `stroke`: the untouched exactly as they were, the erased gone,
/// the laid after them with fresh ids (`<piece>.<n>`).
pub fn objects_after(objects: &[Value], stroke: &Stroke) -> Vec<Value> {
    let mut out: Vec<Value> = objects
        .iter()
        .filter(|o| {
            !o["id"]
                .as_str()
                .is_some_and(|id| stroke.erased.iter().any(|e| e == id))
        })
        .cloned()
        .collect();
    let mut next: HashMap<String, u64> = HashMap::new();
    for laid in &stroke.laid {
        let short = laid
            .scenery
            .strip_prefix("scenery.")
            .unwrap_or(&laid.scenery)
            .to_string();
        let n = next.entry(short.clone()).or_insert_with(|| {
            objects
                .iter()
                .filter_map(|o| {
                    o["id"]
                        .as_str()?
                        .strip_prefix(&format!("{short}."))?
                        .parse::<u64>()
                        .ok()
                })
                .max()
                .map_or(1, |n| n + 1)
        });
        let id = format!("{short}.{n}");
        *n += 1;
        let mut object = json!({
            "id": id,
            "asset": laid.scenery,
            "x": f64::from(laid.x),
            "z": f64::from(laid.z),
            "yaw": f64::from(laid.yaw),
        });
        if laid.scale != 1.0 {
            object["scale"] = json!(f64::from(laid.scale));
        }
        out.push(object);
    }
    out
}

/// The step that makes `objects` the map's scenery (one undo step).
pub fn step(session: &Session, label: &str, objects: Vec<Value>) -> Edit {
    crate::map::view::step(
        session,
        label,
        vec![Command::Set {
            document: session.path("scenery.json"),
            pointer: "/objects".into(),
            value: Value::Array(objects),
            at: None,
        }],
    )
}

/// The step a stroke of the session's brush along `path` makes (`erase`: Shift), with
/// its count for the panel; none when it changes nothing.
pub fn finish(
    session: &mut Session,
    content: &Content,
    docs: &crate::map::view::Docs,
    path: &[[f32; 2]],
    erase: bool,
) -> Option<Edit> {
    session.blocks.scatter.preview = None;
    let map = session.map.as_ref()?;
    let brush = &session.blocks.scatter;
    let set = brush.set(&content.scatter)?;
    let lay = match Lay::of(brush, set, content) {
        Ok(lay) => lay,
        Err(why) => {
            session.blocks.scatter.note = Some(why);
            return None;
        }
    };
    let ground = match Ground::of(map, content) {
        Ok(ground) => ground,
        Err(why) => {
            session.blocks.scatter.note = Some(why);
            return None;
        }
    };
    let symmetry = session.blocks.symmetry;
    let size = map.size;
    let mirror = |p: [f32; 2]| (symmetry != super::Symmetry::None).then(|| symmetry.point(p, size));
    let objects = docs.scenery["objects"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let stroke = stroke(&ground, &objects, content, &lay, path, erase, mirror);
    session.blocks.scatter.seed = session.blocks.scatter.seed.wrapping_add(1);
    let (laid, gone) = (stroke.laid.len(), stroke.erased.len());
    if laid == 0 && gone == 0 {
        session.blocks.scatter.note = Some(if erase {
            "Nothing of the set under the brush.".into()
        } else {
            "Nothing fits there.".into()
        });
        return None;
    }
    session.blocks.scatter.note = Some(if erase {
        format!("Took away {gone}.")
    } else {
        format!("Laid {laid}.")
    });
    let label = if erase {
        "Erase scenery"
    } else {
        "Scatter scenery"
    };
    let after = objects_after(&objects, &stroke);
    // The map takes the step from the store, as any edit (its world is made again).
    Some(step(session, label, after))
}

/// Where the stroke under way along `path` on `map` would lay its pieces (x, z,
/// radius), or (with `erase`) the pieces it would take away: worked out again only when
/// the path grows.
pub fn preview(
    map: &UtcMap,
    brush: &mut Brush,
    symmetry: super::Symmetry,
    content: &Content,
    path: &[[f32; 2]],
    erase: bool,
) -> Vec<[f32; 3]> {
    if let Some((points, was, shown)) = &brush.preview
        && *points == path.len()
        && *was == erase
    {
        return shown.clone();
    }
    let shown: Vec<[f32; 3]> = (|| {
        let set = brush.set(&content.scatter)?;
        let lay = Lay::of(brush, set, content).ok()?;
        let ground = Ground::of(map, content).ok()?;
        let size = map.size;
        let mirror =
            |p: [f32; 2]| (symmetry != super::Symmetry::None).then(|| symmetry.point(p, size));
        let objects: Vec<Value> = map
            .authoring
            .objects
            .iter()
            .filter_map(|o| serde_json::to_value(o).ok())
            .collect();
        let stroke = stroke(&ground, &objects, content, &lay, path, erase, mirror);
        if erase {
            Some(
                map.authoring
                    .objects
                    .iter()
                    .filter(|o| stroke.erased.contains(&o.id))
                    .map(|o| [o.x as f32, o.z as f32, 0.6])
                    .collect(),
            )
        } else {
            Some(
                stroke
                    .laid
                    .iter()
                    .map(|l| [l.x, l.z, radius_of(&lay, l)])
                    .collect(),
            )
        }
    })()
    .unwrap_or_default();
    brush.preview = Some((path.len(), erase, shown.clone()));
    shown
}

/// The Scatter brush in the view: its ring, and while dragging where the stroke lays its
/// pieces (or, with Shift, the pieces it takes away); they become scenery when it ends.
pub(super) struct Hooks;

impl super::Tool for Hooks {
    fn hover(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        _pass: &mut super::frame::Pass,
        _op: &mut super::BlockOp,
        _c: (i32, i32),
        p: glam::Vec3,
    ) {
        if let Some(map) = session.map.as_ref() {
            f.ring(map, p, f.radius, egui::Color32::from_white_alpha(200));
        }
    }

    fn drag(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        _pass: &mut super::frame::Pass,
        op: &super::BlockOp,
        _drag: &super::Drag,
        p: glam::Vec3,
    ) {
        let Some(map) = session.map.as_ref() else {
            return;
        };
        f.ring(map, p, f.radius, egui::Color32::from_white_alpha(200));
        let Some(content) = f.content else {
            return;
        };
        let color = if f.shift {
            egui::Color32::from_rgb(240, 90, 80)
        } else {
            egui::Color32::from_rgb(140, 220, 120)
        };
        let symmetry = session.blocks.symmetry;
        let shown = preview(
            map,
            &mut session.blocks.scatter,
            symmetry,
            content,
            &op.path,
            f.shift,
        );
        for [x, z, r] in shown {
            let y = crate::map::tools::ground_at(map, x, z);
            f.ring(map, glam::Vec3::new(x, y, z), r.max(0.3), color);
        }
    }

    fn pointed(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        _pass: &mut super::frame::Pass,
    ) {
        if let Some(map) = session.map.as_ref() {
            f.mirrored_ring(map);
        }
    }

    /// The stroke becomes one step of scenery.
    fn finish(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        pass: &mut super::frame::Pass,
        op: super::BlockOp,
        _grabbed: bool,
    ) {
        if let (Some(content), Some(docs)) = (f.content, f.docs) {
            pass.edits
                .extend(finish(session, content, docs, &op.path, f.shift));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::map::blocks::Block;

    /// A flat 128-cell map at level 1 with a raised plateau (level 2) on x 64–96, a pond
    /// (deep water) on z 64–96 west of it, and a ramp column.
    fn blocks() -> Blocks {
        let mut blocks = Blocks::flat(128);
        let column = |w: i32| w + MAP_HALO as i32;
        for cz in column(0)..column(128) {
            for cx in column(64)..column(96) {
                blocks.set(cx, cz, Block::ground(2));
            }
        }
        for cz in column(64)..column(96) {
            for cx in column(16)..column(48) {
                blocks.set(
                    cx,
                    cz,
                    Block {
                        kind: BlockKind::Deep,
                        ..Block::ground(1)
                    },
                );
            }
        }
        blocks.set(
            column(20),
            column(20),
            Block {
                kind: BlockKind::Ramp,
                ..Block::ground(1)
            },
        );
        blocks
    }

    fn ground() -> Ground {
        Ground::new(
            128,
            blocks(),
            vec![[110.0, 110.0, 16.0]],
            Vec::new(),
            Vec::new(),
        )
    }

    fn lay(mode: Mode) -> Lay {
        Lay {
            pieces: vec![
                Piece {
                    scenery: "scenery.a".into(),
                    weight: 3.0,
                    radius: 0.8,
                    scale: [0.7, 1.3],
                },
                Piece {
                    scenery: "scenery.b".into(),
                    weight: 1.0,
                    radius: 1.6,
                    scale: [0.7, 1.3],
                },
            ],
            scale: [0.7, 1.3],
            radius: 10.0,
            density: 0.6,
            mode,
            reach: 3.0,
            seed: 7,
            on_closed: false,
        }
    }

    #[test]
    fn the_same_stroke_lays_the_same_pieces_and_a_longer_one_only_adds() {
        let ground = ground();
        let lay = lay(Mode::Area);
        let path = [[30.0, 20.0], [36.0, 22.0], [42.0, 26.0]];
        let short = scatter(&ground, &lay, &path[..2]);
        let long = scatter(&ground, &lay, &path);
        assert!(short.len() > 5, "{} laid", short.len());
        assert!(long.len() > short.len());
        assert_eq!(long[..short.len()], short[..]);
        assert_eq!(scatter(&ground, &lay, &path), long);
        assert_ne!(
            scatter(
                &ground,
                &Lay {
                    seed: 8,
                    ..lay.clone()
                },
                &path
            ),
            long
        );
        // Kept apart by their footprints, scaled within the range, any way round.
        for (i, a) in long.iter().enumerate() {
            assert!((0.7..=1.3).contains(&a.scale), "{}", a.scale);
            let ra = radius_of(&lay, a);
            for b in &long[i + 1..] {
                let near = SPACING * (ra + radius_of(&lay, b));
                assert!((a.x - b.x).hypot(a.z - b.z) > near - 0.03);
            }
        }
    }

    #[test]
    fn the_forest_floor_frame_takes_pieces_but_none_reach_into_play() {
        let mut blocks = blocks();
        let column = |w: i32| w + MAP_HALO as i32;
        for cz in column(0)..column(32) {
            for cx in column(0)..column(64) {
                blocks.set(
                    cx,
                    cz,
                    Block {
                        kind: BlockKind::Wall,
                        ..Block::ground(1)
                    },
                );
            }
        }
        let ground = Ground::new(128, blocks, Vec::new(), Vec::new(), Vec::new());
        let lay = Lay {
            density: 1.0,
            radius: 20.0,
            ..lay(Mode::Area)
        };
        // A stroke along the frame's edge with play.
        let laid = scatter(&ground, &lay, &[[10.0, 32.0], [50.0, 32.0]]);
        assert!(laid.iter().any(|l| ground.cell(l.x, l.z) == Cell::Frame(1)));
        for l in &laid {
            let r = radius_of(&lay, l) * 0.6;
            let here = ground.cell(l.x, l.z);
            for (dx, dz) in [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)] {
                assert_eq!(ground.cell(l.x + dx, l.z + dz), here, "{l:?}");
            }
        }
    }

    /// A set that says `onClosed` dresses rock (the frame's tops) and never water; any
    /// other keeps off rock. A piece's own scale range holds for it alone.
    #[test]
    fn closed_ground_takes_only_sets_made_for_it_and_pieces_keep_their_scale() {
        let mut blocks = blocks();
        let column = |w: i32| w + MAP_HALO as i32;
        for cz in column(0)..column(40) {
            for cx in column(0)..column(60) {
                blocks.set(
                    cx,
                    cz,
                    Block {
                        kind: BlockKind::Rock,
                        ..Block::ground(1)
                    },
                );
            }
        }
        let ground = Ground::new(128, blocks, Vec::new(), Vec::new(), Vec::new());
        let mut lay = Lay {
            density: 1.0,
            radius: 12.0,
            ..lay(Mode::Area)
        };
        lay.pieces[1].scale = [2.0, 2.5];
        let rock = [[30.0, 20.0]];
        assert!(scatter(&ground, &lay, &rock).is_empty(), "rock is closed");
        let on_closed = Lay {
            on_closed: true,
            ..lay.clone()
        };
        let laid = scatter(&ground, &on_closed, &rock);
        assert!(!laid.is_empty());
        for l in &laid {
            assert_eq!(ground.cell(l.x, l.z), Cell::Closed(1), "{l:?}");
            let range = if l.scenery == "scenery.b" {
                2.0..=2.5
            } else {
                0.7..=1.3
            };
            assert!(range.contains(&l.scale), "{l:?}");
        }
        // Never on water: the pond west of the plateau.
        let pond = scatter(&ground, &on_closed, &[[32.0, 80.0]]);
        assert!(
            pond.iter()
                .all(|l| !matches!(ground.cell(l.x, l.z), Cell::Water(_))),
            "{pond:?}"
        );
    }

    #[test]
    fn ground_pieces_refuse_ramps_water_and_starts() {
        let ground = ground();
        let lay = Lay {
            density: 1.0,
            radius: 30.0,
            ..lay(Mode::Area)
        };
        // Strokes over the pond, the ramp and the start.
        let laid = scatter(
            &ground,
            &lay,
            &[[32.0, 80.0], [20.0, 20.0], [110.0, 110.0], [64.0, 64.0]],
        );
        assert!(!laid.is_empty());
        for l in &laid {
            assert!(
                matches!(ground.cell(l.x, l.z), Cell::Open(_)),
                "{l:?} on {:?}",
                ground.cell(l.x, l.z)
            );
            assert!((l.x - 110.0).hypot(l.z - 110.0) > START_CLEAR);
        }
    }

    #[test]
    fn edge_modes_keep_to_their_edge() {
        let ground = ground();
        let path = [[50.0, 40.0], [74.0, 40.0]];
        let base = Lay {
            density: 1.0,
            radius: 10.0,
            ..lay(Mode::Rim)
        };
        let rim = scatter(&ground, &base, &path);
        assert!(!rim.is_empty());
        for l in &rim {
            // On the plateau, within reach of its edge at x = 64.
            assert!(l.x >= 64.0 && l.x < 64.0 + 3.0 + 0.5, "{l:?}");
        }
        let foot = scatter(
            &ground,
            &Lay {
                mode: Mode::Foot,
                ..base.clone()
            },
            &path,
        );
        assert!(!foot.is_empty());
        for l in &foot {
            assert!(l.x < 64.0 && l.x > 64.0 - 3.0 - 1.5, "{l:?}");
        }
    }

    #[test]
    fn erasing_takes_only_the_sets_pieces_under_the_brush() {
        let lay = lay(Mode::Area);
        let objects = vec![
            json!({"id": "a.1", "asset": "scenery.a", "x": 10.0, "z": 10.0}),
            json!({"id": "b.1", "asset": "model.b", "x": 12.0, "z": 10.0}),
            json!({"id": "c.1", "asset": "scenery.c", "x": 11.0, "z": 10.0}),
            json!({"id": "a.2", "asset": "scenery.a", "x": 60.0, "z": 60.0}),
        ];
        let by: HashMap<&str, &str> = [("model.b", "scenery.b")].into();
        let gone = erased(&objects, &lay, &by, &[[10.0, 10.0]]);
        assert_eq!(gone, ["a.1", "b.1"]);
        let stroke = Stroke {
            laid: vec![Laid {
                scenery: "scenery.a".into(),
                x: 5.0,
                z: 5.0,
                yaw: 0.5,
                scale: 1.0,
            }],
            erased: gone,
        };
        let after = objects_after(&objects, &stroke);
        assert_eq!(after.len(), 3);
        assert_eq!(after[0], objects[2]);
        assert_eq!(after[2]["id"], "a.3");
        assert!(after[2].get("scale").is_none());
    }
}
