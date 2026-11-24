//! The Detail brush (D133): lays the biome's ground details along a stroke, pieces of the
//! picked kind scattered by the brush's density, size and turn, and takes them away again
//! (Shift, or its eraser). With no radius it lays one piece a click, turned the way the
//! click is dragged.
//!
//! One function scatters for the view and for MCP (`map_details`), so a stroke is the
//! same wherever it comes from; a stroke that grows only adds to what it already laid, so
//! the picture under the pointer holds still. A stroke is one undo step: the map's
//! `details.json` whole.

use crate::document::Command;
use crate::map::Session;
use crate::tabs::Edit;
use canopy_content::map::{Detail, MAX_DETAILS};
use canopy_render::environment::{DetailPiece, DetailSet};
use serde_json::json;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// How near two details of one kind may lie, as a share of their sizes together: stones
/// touch but do not sit in each other.
const SPACING: f32 = 0.9;

/// The narrowest brush that scatters; below it the brush lays one piece a click.
pub const SCATTER_FROM: f32 = 0.25;

/// The widest brush, metres.
pub const WIDEST: f32 = 12.0;

/// What the brush lays.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Pick {
    /// Nothing: it takes away whatever lies under it.
    Eraser,
    /// A group's pieces, mixed. One the set does not have stands for its most solid.
    Group(String),
    /// One piece.
    Piece(String),
    /// Not chosen yet: the set's most solid group.
    #[default]
    Unset,
}

/// The Detail brush as the strip sets it.
#[derive(Debug, Clone)]
pub struct Brush {
    /// The detail set laid from; one the biome does not have stands for its first.
    pub set: String,
    pub pick: Pick,
    /// Metres; under [`SCATTER_FROM`] it lays one piece a click.
    pub radius: f32,
    /// How much of the ground under the brush the pieces cover, 0–1.
    pub density: f32,
    /// The pieces' size against their own.
    pub size: f32,
    /// How much of each piece's own range of sizes is used, 0–1.
    pub vary: f32,
    /// How far a piece turns from the stroke's direction, degrees either way (180: any way).
    pub turn: f32,
    /// What the next stroke's chances come from; each stroke takes the next.
    pub seed: u64,
    /// The stroke under way.
    pub stroke: Option<Stroke>,
    /// The tool was the Detail brush last frame: picking it turns to the dressed world.
    pub entered: bool,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            set: String::new(),
            pick: Pick::Unset,
            radius: 2.0,
            density: 0.2,
            size: 1.0,
            vary: 1.0,
            turn: 180.0,
            seed: 1,
            stroke: None,
            entered: false,
        }
    }
}

/// A stroke under way: the details as they were before it, and what of it the map shows.
#[derive(Debug, Clone)]
pub struct Stroke {
    before: Vec<Detail>,
    shown: Option<Shown>,
}

/// What decides a stroke's picture: its points so far, where the pointer is (a single
/// piece turns towards it), and whether it erases.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    points: usize,
    pointer: [i32; 2],
    erase: bool,
}

/// What a stroke lays, for [`scatter`] and [`stamp`].
#[derive(Debug, Clone)]
pub struct Lay<'a> {
    pub set: &'a DetailSet,
    /// The pieces laid, mixed evenly: their places in the set's `pieces`.
    pub pieces: Vec<usize>,
    pub radius: f32,
    pub density: f32,
    pub size: f32,
    pub vary: f32,
    /// Radians either way.
    pub turn: f32,
    pub seed: u64,
}

/// What a stroke takes away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope<'a> {
    /// Every detail, whatever its set.
    All,
    /// A group's pieces.
    Group(&'a str),
    /// One piece.
    Piece(&'a str),
}

impl Brush {
    /// The set it lays from among the biome's.
    pub fn set<'a>(&self, sets: &'a [DetailSet]) -> Option<&'a DetailSet> {
        sets.iter().find(|s| s.id == self.set).or(sets.first())
    }

    /// The group it lays from: the picked group or the picked piece's, the set's most
    /// solid one when the pick names nothing of the set. None for the eraser.
    pub fn group<'a>(&'a self, set: &'a DetailSet) -> Option<&'a str> {
        let known = |group: &str| set.pieces.iter().any(|p| p.group == group);
        match &self.pick {
            Pick::Eraser => None,
            Pick::Group(group) if known(group) => Some(group),
            Pick::Piece(piece) if set.piece(piece).is_some() => {
                set.piece(piece).map(|(_, p)| p.group.as_str())
            }
            _ => solid(set),
        }
    }

    /// What it lays from `set`; no pieces for the eraser.
    pub fn lay<'a>(&self, set: &'a DetailSet) -> Lay<'a> {
        let pieces = match (&self.pick, self.group(set)) {
            (Pick::Piece(piece), Some(_)) if set.piece(piece).is_some() => {
                set.piece(piece).map(|(i, _)| i).into_iter().collect()
            }
            (_, Some(group)) => pieces_of(set, group),
            (_, None) => Vec::new(),
        };
        Lay {
            set,
            pieces,
            radius: self.radius,
            density: self.density,
            size: self.size,
            vary: self.vary,
            turn: self.turn.to_radians(),
            seed: self.seed,
        }
    }
}

/// The places in `set`'s pieces of `group`'s.
pub fn pieces_of(set: &DetailSet, group: &str) -> Vec<usize> {
    set.pieces
        .iter()
        .enumerate()
        .filter(|(_, p)| p.group == group)
        .map(|(i, _)| i)
        .collect()
}

/// The group of `set` that stands highest off the ground (the first of them): what a
/// brush lays before anything is picked.
fn solid(set: &DetailSet) -> Option<&str> {
    let mut best: Option<&DetailPiece> = None;
    for piece in &set.pieces {
        if best.is_none_or(|b| piece.relief > b.relief) {
            best = Some(piece);
        }
    }
    best.map(|p| p.group.as_str())
}

/// A piece's depth for each metre of its width.
fn aspect(piece: &DetailPiece) -> f32 {
    piece.span[1].max(1) as f32 / piece.span[0].max(1) as f32
}

/// How much of a flat piece's square (a stain, wet sand) it reaches: its cover fades out
/// well inside the square, and stains melt into each other where they meet.
const FLAT_REACH: f32 = 0.45;

/// The radius of the circle as large as a piece lying `size` wide (a flat one's visible
/// middle).
fn reach(piece: &DetailPiece, size: f32) -> f32 {
    let flat = if piece.relief > 0.0 { 1.0 } else { FLAT_REACH };
    0.5 * size * aspect(piece).sqrt() * flat
}

/// Chances that come the same on every machine (SplitMix64), one stream for each point
/// of a stroke.
struct Chance(u64);

impl Chance {
    fn new(seed: u64, stream: u64) -> Self {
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
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// What a set's pieces are by name: their group's place among the set's layers, and the
/// piece.
fn by_name(set: &DetailSet) -> HashMap<&str, (usize, &DetailPiece)> {
    let groups = set.groups();
    set.pieces
        .iter()
        .map(|p| {
            let group = groups.iter().position(|g| *g == p.group).unwrap_or(0);
            (p.name.as_str(), (group, p))
        })
        .collect()
}

/// A detail lying in a [`Field`]: its place, its reach and its group.
type Lying = (f32, f32, f32, usize);

/// Where details of each group lie, for keeping new ones off them.
struct Field {
    cell: f32,
    cells: HashMap<(i32, i32), Vec<Lying>>,
}

impl Field {
    /// The details of `set` among `details`; `widest` is the largest reach to come.
    fn new(details: &[Detail], set: &DetailSet, widest: f32) -> Self {
        let names = by_name(set);
        let known: Vec<Lying> = details
            .iter()
            .filter(|d| d.set == set.id)
            .filter_map(|d| {
                let (group, piece) = names.get(d.piece.as_str())?;
                Some((d.x as f32, d.z as f32, reach(piece, d.size as f32), *group))
            })
            .collect();
        let widest = known.iter().fold(widest, |w, k| w.max(k.2));
        let mut field = Field {
            cell: (SPACING * 2.0 * widest).max(1.0),
            cells: HashMap::new(),
        };
        for (x, z, r, group) in known {
            field.add(x, z, r, group);
        }
        field
    }

    fn key(&self, x: f32, z: f32) -> (i32, i32) {
        (
            (x / self.cell).floor() as i32,
            (z / self.cell).floor() as i32,
        )
    }

    fn add(&mut self, x: f32, z: f32, r: f32, group: usize) {
        self.cells
            .entry(self.key(x, z))
            .or_default()
            .push((x, z, r, group));
    }

    /// Whether a detail of `group` reaching `r` may lie at (`x`, `z`).
    fn free(&self, x: f32, z: f32, r: f32, group: usize) -> bool {
        let (cx, cz) = self.key(x, z);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let Some(cell) = self.cells.get(&(cx + dx, cz + dz)) else {
                    continue;
                };
                for &(ox, oz, or, other) in cell {
                    let near = SPACING * (r + or);
                    if other == group && (ox - x).powi(2) + (oz - z).powi(2) < near * near {
                        return false;
                    }
                }
            }
        }
        true
    }
}

fn round(value: f32) -> f64 {
    (f64::from(value) * 100.0).round() / 100.0
}

/// An angle within half a turn of zero, to the hundredth.
fn turned(yaw: f32) -> f64 {
    let yaw = (yaw + PI).rem_euclid(TAU) - PI;
    round(yaw)
}

/// One piece of `lay` by `chance`: its place in the set, the piece and how wide it lies.
fn drawn<'a>(lay: &Lay<'a>, which: f32, size: f32) -> (usize, &'a DetailPiece, f32) {
    let n = lay.pieces.len();
    let index = lay.pieces[((which * n as f32) as usize).min(n - 1)];
    let piece = &lay.set.pieces[index];
    let share = 0.5 + (size - 0.5) * lay.vary.clamp(0.0, 1.0);
    let width = piece.size[0] + (piece.size[1] - piece.size[0]) * share;
    (index, piece, (width * lay.size).clamp(0.02, 64.0))
}

/// Scatters `lay` along `path` (world x, z) onto `details`: over the brush's circle at
/// its first point and over the strip the brush sweeps to each further one, each point
/// from chances of its own, so a longer path only adds to what a shorter one laid. A
/// piece is left out where it would sit in another of its group. Returns how many it
/// added.
pub fn scatter(details: &mut Vec<Detail>, lay: &Lay, path: &[[f32; 2]]) -> usize {
    let radius = lay.radius.min(WIDEST);
    if lay.pieces.is_empty() || path.is_empty() || radius < SCATTER_FROM {
        return 0;
    }
    let groups = lay.set.groups();
    let layer = |piece: &DetailPiece| groups.iter().position(|g| *g == piece.group).unwrap_or(0);
    let mut widest = 0.0f32;
    let mut area = 0.0f32;
    for &i in &lay.pieces {
        let piece = &lay.set.pieces[i];
        let middle = (piece.size[0] + piece.size[1]) * 0.5 * lay.size;
        widest = widest.max(reach(piece, piece.size[1].max(piece.size[0]) * lay.size));
        // The ground it covers: its circle's, as wide as the piece's square or a flat one's middle.
        let across = 2.0 * reach(piece, middle);
        area += across * across;
    }
    let area = (area / lay.pieces.len() as f32).max(1e-4);
    let mut field = Field::new(details, lay.set, widest);
    let before = details.len();
    for (i, &[x, z]) in path.iter().enumerate() {
        let mut chance = Chance::new(lay.seed, i as u64);
        // The strip from the point before, or the circle round the first.
        let from = (i > 0).then(|| path[i - 1]);
        let along = match (from, path.get(1)) {
            (Some(from), _) => [x - from[0], z - from[1]],
            (None, Some(next)) => [next[0] - x, next[1] - z],
            (None, None) => [0.0, 0.0],
        };
        let length = along[0].hypot(along[1]);
        let heading = if length > 1e-3 {
            along[1].atan2(along[0])
        } else {
            0.0
        };
        let ground = match from {
            Some(_) => 2.0 * radius * length,
            None => PI * radius * radius,
        };
        let expected = lay.density.clamp(0.0, 1.0) * ground / area;
        let count = expected.floor() as usize + usize::from(chance.unit() < expected.fract());
        for _ in 0..count {
            // Every piece takes its five chances whether it stays or not.
            let (a, b, which, size, turn) = (
                chance.unit(),
                chance.unit(),
                chance.unit(),
                chance.unit(),
                chance.unit(),
            );
            let (px, pz) = match from {
                Some(from) => {
                    let across = (b * 2.0 - 1.0) * radius;
                    let (ux, uz) = (along[0] / length.max(1e-3), along[1] / length.max(1e-3));
                    (
                        from[0] + along[0] * a - uz * across,
                        from[1] + along[1] * a + ux * across,
                    )
                }
                None => {
                    let (angle, out) = (a * TAU, radius * b.sqrt());
                    (x + angle.cos() * out, z + angle.sin() * out)
                }
            };
            let (_, piece, width) = drawn(lay, which, size);
            let r = reach(piece, width);
            let group = layer(piece);
            if details.len() >= MAX_DETAILS || !field.free(px, pz, r, group) {
                continue;
            }
            field.add(px, pz, r, group);
            details.push(Detail {
                set: lay.set.id.clone(),
                piece: piece.name.clone(),
                x: round(px),
                z: round(pz),
                yaw: turned(heading + (turn * 2.0 - 1.0) * lay.turn.clamp(0.0, PI)),
                size: round(width),
                patch: None,
            });
        }
    }
    details.len() - before
}

/// Lays one piece of `lay` at `at`, turned towards `towards` when that is a way off (a
/// click dragged), else by the brush's turn. Returns how many it added.
pub fn stamp(
    details: &mut Vec<Detail>,
    lay: &Lay,
    at: [f32; 2],
    towards: Option<[f32; 2]>,
) -> usize {
    if lay.pieces.is_empty() || details.len() >= MAX_DETAILS {
        return 0;
    }
    let mut chance = Chance::new(lay.seed, 0);
    let (which, size, turn) = (chance.unit(), chance.unit(), chance.unit());
    let (_, piece, width) = drawn(lay, which, size);
    let aim = towards
        .map(|t| [t[0] - at[0], t[1] - at[1]])
        .filter(|d| d[0].hypot(d[1]) > 0.2);
    let yaw = match aim {
        Some(d) => d[1].atan2(d[0]),
        None => (turn * 2.0 - 1.0) * lay.turn.clamp(0.0, PI),
    };
    details.push(Detail {
        set: lay.set.id.clone(),
        piece: piece.name.clone(),
        x: round(at[0]),
        z: round(at[1]),
        yaw: turned(yaw),
        size: round(width),
        patch: None,
    });
    1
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

/// Takes away the details in `scope` whose middle lies within `radius` of `path`; with
/// no radius, at each point of the path the topmost one lying under it. Returns how many
/// it took.
pub fn erase(
    details: &mut Vec<Detail>,
    set: &DetailSet,
    scope: Scope,
    path: &[[f32; 2]],
    radius: f32,
) -> usize {
    let names = by_name(set);
    let within = |d: &Detail| match scope {
        Scope::All => true,
        Scope::Piece(piece) => d.set == set.id && d.piece == piece,
        Scope::Group(group) => {
            d.set == set.id
                && names
                    .get(d.piece.as_str())
                    .is_some_and(|(_, p)| p.group == group)
        }
    };
    let before = details.len();
    if radius >= SCATTER_FROM {
        details.retain(|d| !(within(d) && distance(path, d.x as f32, d.z as f32) <= radius));
    } else {
        for &[x, z] in path {
            // The topmost: the last of the highest layer.
            let mut top: Option<(usize, usize)> = None;
            for (i, d) in details.iter().enumerate() {
                if !within(d) {
                    continue;
                }
                let (layer, r) = names
                    .get(d.piece.as_str())
                    .filter(|_| d.set == set.id)
                    .map_or((0, 0.5 * d.size as f32), |(layer, p)| {
                        (*layer, reach(p, d.size as f32))
                    });
                let off = (d.x as f32 - x).hypot(d.z as f32 - z);
                if off <= r.max(0.15) && top.is_none_or(|(l, _)| layer >= l) {
                    top = Some((layer, i));
                }
            }
            if let Some((_, i)) = top {
                details.remove(i);
            }
        }
    }
    before - details.len()
}

/// The details of the session's map after the brush went along `path` to `pointer`:
/// laid, or with `erase` taken away. None when the map's biome has no details.
pub fn after(
    brush: &Brush,
    sets: &[DetailSet],
    before: &[Detail],
    path: &[[f32; 2]],
    pointer: [f32; 2],
    erase: bool,
    mirror: impl Fn([f32; 2]) -> Option<[f32; 2]>,
) -> Option<Vec<Detail>> {
    let set = brush.set(sets)?;
    let mut details = before.to_vec();
    let lay = brush.lay(set);
    let erase = erase || brush.pick == Pick::Eraser;
    // Shift takes away what the brush lays: the one piece, or the kind's.
    let scope = match &brush.pick {
        Pick::Eraser => Scope::All,
        Pick::Piece(name) if set.piece(name).is_some() => Scope::Piece(name),
        _ => brush.group(set).map_or(Scope::All, Scope::Group),
    };
    // The stroke, and its twin in the mirror from chances of its own.
    let twin: Option<Vec<[f32; 2]>> = path.iter().map(|p| mirror(*p)).collect();
    let strokes = [(Some(path.to_vec()), pointer, lay.seed), {
        let pointer = mirror(pointer).unwrap_or(pointer);
        (twin, pointer, lay.seed ^ 0x5DEE_CE66)
    }];
    for (path, pointer, seed) in strokes {
        let Some(path) = path.filter(|p| !p.is_empty()) else {
            continue;
        };
        let lay = Lay {
            seed,
            ..lay.clone()
        };
        if erase {
            // A scattering brush erases up to the pointer; a single click only where
            // it was pressed.
            let mut path = path;
            if brush.radius >= SCATTER_FROM {
                path.push(pointer);
            } else {
                path.truncate(1);
            }
            self::erase(&mut details, set, scope, &path, brush.radius);
        } else if brush.radius >= SCATTER_FROM {
            scatter(&mut details, &lay, &path);
        } else {
            stamp(&mut details, &lay, path[0], Some(pointer));
        }
    }
    Some(details)
}

/// The sets the session's map may lay: its biome's, from the scene last built.
pub fn sets(session: &Session) -> Option<std::sync::Arc<crate::map::Scene>> {
    session
        .scene
        .clone()
        .filter(|s| !s.light.biome.details.is_empty())
}

/// Shows the stroke along `path` to `pointer` on the session's map, before it is a step.
pub fn show(session: &mut Session, path: &[[f32; 2]], pointer: [f32; 2], erase: bool) {
    let Some(scene) = sets(session) else {
        return;
    };
    let Some(map) = &session.map else {
        return;
    };
    let size = map.size;
    let shown = Shown {
        points: path.len(),
        pointer: [
            (pointer[0] * 20.0).round() as i32,
            (pointer[1] * 20.0).round() as i32,
        ],
        erase,
    };
    let brush = &mut session.blocks.detail;
    // A scattered stroke changes only when it grows; an eraser and a single piece
    // follow the pointer.
    let follows = erase || brush.pick == Pick::Eraser || brush.radius < SCATTER_FROM;
    let stroke = brush.stroke.get_or_insert_with(|| Stroke {
        before: map.authoring.details.clone(),
        shown: None,
    });
    let same = stroke.shown.as_ref().is_some_and(|s| {
        s.points == shown.points
            && s.erase == shown.erase
            && (!follows || s.pointer == shown.pointer)
    });
    if same {
        return;
    }
    stroke.shown = Some(shown);
    let symmetry = session.blocks.symmetry;
    let mirror = |p: [f32; 2]| (symmetry != super::Symmetry::None).then(|| symmetry.point(p, size));
    let brush = &session.blocks.detail;
    let Some(stroke) = &brush.stroke else {
        return;
    };
    let details = after(
        brush,
        &scene.light.biome.details,
        &stroke.before,
        path,
        pointer,
        erase,
        mirror,
    );
    if let (Some(details), Some(map)) = (details, &mut session.map) {
        map.authoring.details = details;
        session.refresh_details();
    }
}

/// Ends the stroke under way: the map shows it already, and it becomes one undo step
/// (none when it changed nothing). `exists`: the map has a `details.json`.
pub fn finish(
    session: &mut Session,
    exists: bool,
    path: &[[f32; 2]],
    pointer: [f32; 2],
    erase: bool,
) -> Option<Edit> {
    // The last of the stroke, whatever the view last showed of it.
    if let Some(stroke) = &mut session.blocks.detail.stroke {
        stroke.shown = None;
    }
    show(session, path, pointer, erase);
    let stroke = session.blocks.detail.stroke.take()?;
    session.blocks.detail.seed = session.blocks.detail.seed.wrapping_add(1);
    let details = &session.map.as_ref()?.authoring.details;
    if *details == stroke.before {
        return None;
    }
    let label = if details.len() < stroke.before.len() {
        "Erase details"
    } else {
        "Lay details"
    };
    let edit = step(session, label, exists, details);
    session.own = true;
    Some(edit)
}

/// Gives up the stroke under way: the map as it was before it.
pub fn abandon(session: &mut Session) {
    if let Some(stroke) = session.blocks.detail.stroke.take()
        && let Some(map) = &mut session.map
        && map.authoring.details != stroke.before
    {
        map.authoring.details = stroke.before;
        session.refresh_details();
    }
}

/// The step that makes `details` the map's (`exists`: it has a `details.json`).
pub fn step(session: &Session, label: &str, exists: bool, details: &[Detail]) -> Edit {
    let document = session.path(canopy_content::map::package::DETAILS_FILE);
    let value = serde_json::to_value(details).unwrap_or_default();
    let command = if exists {
        Command::Set {
            document,
            pointer: "/details".into(),
            value,
            at: None,
        }
    } else {
        Command::Create {
            document,
            value: json!({ "details": value }),
        }
    };
    crate::map::view::step(session, label, vec![command])
}

/// The Detail brush in the view: its ring, the stroke shown as it goes (on the dressed
/// world, which it lays on), one step when it ends.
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
            f.ring(
                map,
                p,
                f.radius.max(0.15),
                egui::Color32::from_white_alpha(200),
            );
        }
    }

    fn drag(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        pass: &mut super::frame::Pass,
        op: &super::BlockOp,
        _drag: &super::Drag,
        p: glam::Vec3,
    ) {
        if let Some(map) = session.map.as_ref() {
            f.ring(
                map,
                p,
                f.radius.max(0.15),
                egui::Color32::from_white_alpha(200),
            );
        }
        pass.stroke = f.dressed.then(|| (op.path.clone(), [p.x, p.z], f.shift));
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

    /// The stroke becomes a step; without the map's documents it is given up.
    fn finish(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        pass: &mut super::frame::Pass,
        op: super::BlockOp,
        _grabbed: bool,
    ) {
        let pointer = f
            .column
            .map(|(_, p)| [p.x, p.z])
            .or(op.path.last().copied());
        match (f.docs, pointer) {
            (Some(docs), Some(pointer)) if f.dressed => {
                pass.edits
                    .extend(finish(session, docs.details, &op.path, pointer, f.shift));
            }
            _ => abandon(session),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A set of the test's own: two groups, flat marks under round stones.
    fn set() -> DetailSet {
        serde_json::from_value(json!({
            "id": "test",
            "name": "Test",
            "albedo": "none",
            "cells": 8,
            "pieces": [
                {"name": "mark", "group": "Marks", "cell": [0, 0], "span": [2, 2], "size": [2.0, 3.0]},
                {"name": "stone-a", "group": "Stones", "cell": [2, 0], "span": [2, 2], "size": [0.6, 1.0], "relief": 0.04},
                {"name": "stone-b", "group": "Stones", "cell": [4, 0], "span": [2, 1], "size": [0.8, 1.2], "relief": 0.04}
            ]
        }))
        .unwrap()
    }

    fn lay<'a>(set: &'a DetailSet, group: &str) -> Lay<'a> {
        Lay {
            set,
            pieces: pieces_of(set, group),
            radius: 3.0,
            density: 0.6,
            size: 1.0,
            vary: 1.0,
            turn: PI,
            seed: 7,
        }
    }

    #[test]
    fn a_longer_stroke_only_adds_to_a_shorter_one() {
        let set = set();
        let lay = lay(&set, "Stones");
        let path = [[20.0, 20.0], [22.0, 20.5], [24.0, 21.5], [25.0, 23.0]];
        let mut short = Vec::new();
        scatter(&mut short, &lay, &path[..2]);
        let mut long = Vec::new();
        let added = scatter(&mut long, &lay, &path);
        assert!(short.len() > 4, "{} laid", short.len());
        assert!(added > short.len());
        assert_eq!(long[..short.len()], short[..]);
        // The same stroke again is the same stroke.
        let mut again = Vec::new();
        scatter(&mut again, &lay, &path);
        assert_eq!(again, long);
        // Another seed is another stroke.
        let mut other = Vec::new();
        scatter(&mut other, &Lay { seed: 8, ..lay }, &path);
        assert_ne!(other, long);
    }

    #[test]
    fn scattered_pieces_are_the_picked_ones_and_keep_off_each_other() {
        let set = set();
        let lay = Lay {
            density: 1.0,
            size: 1.5,
            ..lay(&set, "Stones")
        };
        let path = [[30.0, 30.0], [36.0, 30.0]];
        let mut details = Vec::new();
        scatter(&mut details, &lay, &path);
        // A second stroke over the first keeps off what lies there.
        scatter(
            &mut details,
            &Lay {
                seed: 99,
                ..lay.clone()
            },
            &path,
        );
        assert!(details.len() > 10);
        let names = by_name(&set);
        for (i, a) in details.iter().enumerate() {
            let piece = names[a.piece.as_str()].1;
            assert_eq!(piece.group, "Stones");
            let size = a.size as f32;
            assert!(size >= piece.size[0] * 1.5 - 0.01 && size <= piece.size[1] * 1.5 + 0.01);
            assert!(distance(&path, a.x as f32, a.z as f32) <= lay.radius + 0.01);
            for b in &details[i + 1..] {
                let near = SPACING
                    * (reach(piece, size) + reach(names[b.piece.as_str()].1, b.size as f32));
                let apart = ((a.x - b.x) as f32).hypot((a.z - b.z) as f32);
                assert!(apart > near - 0.03, "{apart} apart, {near} allowed");
            }
        }
        // Another group may lie under them.
        let marks = scatter(&mut details, &super::tests::lay(&set, "Marks"), &path);
        assert!(marks > 0);
    }

    #[test]
    fn a_turn_of_nothing_follows_the_stroke() {
        let set = set();
        let lay = Lay {
            turn: 0.0,
            ..lay(&set, "Stones")
        };
        let mut details = Vec::new();
        scatter(&mut details, &lay, &[[10.0, 10.0], [10.0, 16.0]]);
        assert!(!details.is_empty());
        for d in &details {
            assert!((d.yaw - f64::from(PI / 2.0)).abs() < 0.011, "{}", d.yaw);
        }
    }

    #[test]
    fn a_stamp_is_one_piece_turned_the_way_it_is_dragged() {
        let set = set();
        let lay = Lay {
            pieces: vec![1],
            vary: 0.0,
            ..lay(&set, "Stones")
        };
        let mut details = Vec::new();
        assert_eq!(stamp(&mut details, &lay, [5.0, 5.0], Some([5.0, 3.0])), 1);
        assert_eq!(details[0].piece, "stone-a");
        assert_eq!(details[0].size, 0.8);
        assert!((details[0].yaw + f64::from(PI / 2.0)).abs() < 0.011);
        // Stamps may lie on each other: they are placed by hand.
        assert_eq!(stamp(&mut details, &lay, [5.0, 5.0], None), 1);
    }

    #[test]
    fn erasing_takes_what_its_scope_covers() {
        let set = set();
        let detail = |piece: &str, x: f64, z: f64| Detail {
            set: "test".into(),
            piece: piece.into(),
            x,
            z,
            yaw: 0.0,
            size: 1.0,
            patch: None,
        };
        let all = vec![
            detail("mark", 10.0, 10.0),
            detail("stone-a", 10.2, 10.0),
            detail("stone-b", 14.0, 10.0),
            detail("stone-a", 30.0, 30.0),
        ];
        let path = [[9.0, 10.0], [15.0, 10.0]];
        let mut details = all.clone();
        assert_eq!(
            erase(&mut details, &set, Scope::Group("Stones"), &path, 1.0),
            2
        );
        assert_eq!(details, vec![all[0].clone(), all[3].clone()]);
        let mut details = all.clone();
        assert_eq!(
            erase(&mut details, &set, Scope::Piece("stone-b"), &path, 1.0),
            1
        );
        let mut details = all.clone();
        assert_eq!(erase(&mut details, &set, Scope::All, &path, 1.0), 3);
        assert_eq!(details, vec![all[3].clone()]);
        // With no radius: the topmost under the point, the stone over the mark.
        let mut details = all.clone();
        assert_eq!(
            erase(&mut details, &set, Scope::All, &[[10.1, 10.0]], 0.0),
            1
        );
        assert_eq!(details[0].piece, "mark");
        assert_eq!(details.len(), 3);
    }

    #[test]
    fn a_brush_lays_the_most_solid_group_until_one_is_picked() {
        let set = set();
        let mut brush = Brush::default();
        assert_eq!(brush.group(&set), Some("Stones"));
        assert_eq!(brush.lay(&set).pieces, vec![1, 2]);
        brush.pick = Pick::Piece("mark".into());
        assert_eq!(brush.group(&set), Some("Marks"));
        assert_eq!(brush.lay(&set).pieces, vec![0]);
        brush.pick = Pick::Eraser;
        assert!(brush.lay(&set).pieces.is_empty());
        // A stroke with the mirror on lays its twin too.
        brush.pick = Pick::Group("Stones".into());
        let path = [[20.0, 20.0], [24.0, 20.0]];
        let sets = [set];
        let one = after(&brush, &sets, &[], &path, [24.0, 20.0], false, |_| None).unwrap();
        let two = after(&brush, &sets, &[], &path, [24.0, 20.0], false, |p| {
            Some([100.0 - p[0], p[1]])
        })
        .unwrap();
        assert!(!one.is_empty() && two.len() > one.len());
        assert_eq!(two[..one.len()], one[..]);
        assert!(two[one.len()..].iter().all(|d| d.x > 70.0));
    }
}
