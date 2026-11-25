//! The map editor's Layout mode (D191): the map from straight above as a designer's map
//! sheet, where it is planned. A picture drawn from the cells (each level its own colour
//! with soft shading and thin contours, cliffs dark, water blue and darker where deep,
//! closed rock dark grey, the void black, the border outside the playable area dimmed),
//! kept as a texture and drawn again only where an edit changed it; over it, crisp cliff
//! lines with hachures on their low side, ramps as bands with a downhill arrow, the grid
//! when near, the placements as symbols, the mirror's axis, passages narrower than the
//! widest unit, and Measure's walks between what is selected with their times at a
//! hero's speed.
//!
//! The view is orthographic: the map editor's tools (Select, Measure, Outlines, Ramps,
//! Place) work in it through its projection as they do in 3D (`super::show`). Pan with
//! the middle or right button, or Space and drag; the wheel zooms to the pointer; Fit (0)
//! shows the map. Split (V) shows the sheet beside the generated world.

use super::{Session, Symmetry, picking};
use crate::theme::*;
use canopy_content::map::blocks::{BASE_HEIGHT, Block, BlockKind, Blocks, LEVEL_HEIGHT};
use canopy_content::map::{MAP_HALO, Playable, UtcMap};
use egui::{Align2, Color32, ColorImage, FontId, Pos2, Rect, Shape, Stroke, pos2, vec2};
use glam::{Mat4, Vec3};
use std::sync::Arc;

/// How far above the map the orthographic eye stands, metres.
const EYE: f32 = 1000.0;
/// The least and most points a metre.
const NEAREST: f32 = 48.0;
const FARTHEST: f32 = 0.15;
/// The picture's pixels per side at most (cells are drawn up to 4 pixels each).
const BUDGET: usize = 1200;

/// The Layout view's camera: the world point at the view's middle and its zoom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub centre: [f32; 2],
    /// Points a metre.
    pub scale: f32,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            centre: [64.0, 64.0],
            scale: 4.0,
        }
    }
}

impl Plan {
    /// The whole map of `size` cells in `rect`, with a margin.
    pub fn fit(size: u32, rect: Rect) -> Self {
        let span = size as f32 + 12.0;
        let scale = (rect.width() / span).min(rect.height() / span);
        Self {
            centre: [size as f32 / 2.0, size as f32 / 2.0],
            scale: scale.clamp(FARTHEST, NEAREST),
        }
    }

    pub fn to_screen(self, rect: Rect, p: [f32; 2]) -> Pos2 {
        rect.center()
            + vec2(
                (p[0] - self.centre[0]) * self.scale,
                (p[1] - self.centre[1]) * self.scale,
            )
    }

    pub fn to_world(self, rect: Rect, p: Pos2) -> [f32; 2] {
        let d = p - rect.center();
        [
            self.centre[0] + d.x / self.scale,
            self.centre[1] + d.y / self.scale,
        ]
    }

    /// The eye and the view-projection that draws the map as [`Plan::to_screen`] does:
    /// north (z = 0) up, east right.
    pub fn matrices(&self, rect: Rect) -> (Vec3, Mat4) {
        let (cx, cz) = (self.centre[0], self.centre[1]);
        let eye = Vec3::new(cx, EYE, cz);
        let view = Mat4::look_at_rh(eye, Vec3::new(cx, 0.0, cz), Vec3::NEG_Z);
        let (w, h) = (
            rect.width().max(1.0) / 2.0 / self.scale,
            rect.height().max(1.0) / 2.0 / self.scale,
        );
        let projection = Mat4::orthographic_rh(-w, w, -h, h, 1.0, EYE * 2.0);
        (eye, projection * view)
    }

    /// The ray straight down through screen point `p`.
    pub fn ray(&self, rect: Rect, p: Pos2) -> picking::Ray {
        let [x, z] = self.to_world(rect, p);
        picking::Ray {
            origin: Vec3::new(x, EYE, z),
            direction: Vec3::NEG_Y,
        }
    }

    /// The ground point under screen point `p`.
    pub fn ground(&self, map: &UtcMap, rect: Rect, p: Pos2) -> Vec3 {
        let [x, z] = self.to_world(rect, p);
        Vec3::new(x, crate::map::tools::ground_at(map, x, z), z)
    }
}

/// The Layout mode's state in a map's session.
#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub plan: Plan,
    /// The view has been fitted to the map once.
    pub fitted: bool,
    /// Fit on the next frame (the bar's Fit, 0).
    pub fit: bool,
    /// The narrow passages are shown.
    pub gaps: bool,
    picture: Option<Picture>,
    cliffs: Option<(Option<u64>, Arc<Edges>)>,
    readouts: Option<Readouts>,
    /// Measure's walks, for the selection and map they were found on.
    measures: Option<Measures>,
}

impl Layout {
    /// Measure's walks as last found: (from, to, metres walked or `None` when no way
    /// leads there, seconds at a hero's speed).
    pub fn measured(&self) -> Vec<(String, String, Option<f32>, Option<f32>)> {
        self.measures.as_ref().map_or_else(Vec::new, |m| {
            m.walks
                .iter()
                .map(|w| {
                    (
                        w.from.clone(),
                        w.to.clone(),
                        w.metres,
                        w.metres.zip(m.speed).map(|(d, v)| d / v),
                    )
                })
                .collect()
        })
    }
}

/// Measure's walks between what is selected (or from the one selected to the starts),
/// found for a selection where it stood on the map as loaded.
/// What Measure's walks were found for: the map's load, and each place selected with
/// where it stood (centimetres).
type MeasureKey = (Option<u64>, Vec<(super::Picked, String, [i64; 2])>);

#[derive(Debug, Clone)]
struct Measures {
    key: MeasureKey,
    walks: Vec<Measured>,
    /// A hero's speed, metres a second.
    speed: Option<f32>,
    /// More was selected than is measured.
    capped: bool,
}

#[derive(Debug, Clone)]
struct Measured {
    from: String,
    to: String,
    path: Vec<[f32; 2]>,
    metres: Option<f32>,
}

/// The map's picture, as last drawn, and what it was drawn from.
#[derive(Clone)]
struct Picture {
    loaded: Option<u64>,
    size: u32,
    area: Playable,
    /// Pixels a cell.
    per: usize,
    source: Arc<Source>,
    image: Arc<ColorImage>,
    texture: egui::TextureHandle,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("loaded", &self.loaded)
            .field("per", &self.per)
            .finish()
    }
}

/// What the picture is drawn from: the blocks, and at every vertex the ground the levels
/// make (ramps included), the sculpted shape over it and the water surface.
#[derive(Clone, PartialEq)]
struct Source {
    blocks: Blocks,
    levels: Vec<f32>,
    shape: Vec<f32>,
    water: Vec<f32>,
}

impl Source {
    fn of(map: &UtcMap) -> Option<Self> {
        let terrain = &map.authoring.terrain;
        let blocks = Blocks::of(terrain)?.ok()?;
        let levels = terrain.heights().ok()?;
        let water = terrain.water_heights().ok()?;
        let n = levels.len();
        let shape = terrain
            .shape
            .as_ref()
            .and_then(|g| canopy_content::map::shape::decode(g, map.size).ok())
            .filter(|cm| cm.len() == n)
            .map_or_else(
                || vec![0.0; n],
                |cm| cm.iter().map(|&c| f32::from(c) / 100.0).collect(),
            );
        Some(Self {
            blocks,
            levels,
            shape,
            water,
        })
    }

    fn vertices(&self) -> usize {
        self.blocks.side as usize + 1
    }
}

/// What the view draws over the picture from the cells: the cliffs, and an arrow down
/// each old ramp of blocks (D140).
#[derive(Debug, Default)]
struct Edges {
    cliffs: Vec<Cliff>,
    ramps: Vec<([f32; 2], [f32; 2])>,
}

/// An arrow down each ramp region of `blocks` (its plane's fall), through its middle,
/// world metres.
fn ramp_arrows(blocks: &Blocks) -> Vec<([f32; 2], [f32; 2])> {
    let planes = blocks.ramp_planes();
    let side = blocks.side as usize;
    let halo = MAP_HALO as f32;
    let mut regions: std::collections::BTreeMap<[u32; 4], (f32, f32, f32)> = Default::default();
    for (k, plane) in planes.iter().enumerate() {
        let Some(p) = plane else {
            continue;
        };
        let key = [
            p.dir[0].to_bits(),
            p.dir[1].to_bits(),
            p.s0.to_bits(),
            p.s1.to_bits(),
        ];
        let r = regions.entry(key).or_insert((0.0, 0.0, 0.0));
        r.0 += (k % side) as f32 + 0.5;
        r.1 += (k / side) as f32 + 0.5;
        r.2 += 1.0;
    }
    regions
        .into_iter()
        .filter(|(_, r)| r.2 >= 4.0)
        .map(|(key, (x, z, n))| {
            // Down is the way from `s0` to `s1`.
            let fall = f32::from_bits(key[3]) - f32::from_bits(key[2]);
            let sign = if fall < 0.0 { -1.0 } else { 1.0 };
            let dir = [sign * f32::from_bits(key[0]), sign * f32::from_bits(key[1])];
            let reach = (0.25 * fall.abs()).min(6.0);
            let middle = [x / n - halo, z / n - halo];
            (
                [middle[0] - dir[0] * reach, middle[1] - dir[1] * reach],
                [middle[0] + dir[0] * reach, middle[1] + dir[1] * reach],
            )
        })
        .collect()
}

/// One metre of cliff: its top edge from `a` to `b` (world metres), and the way down.
#[derive(Debug, Clone, Copy)]
struct Cliff {
    a: [f32; 2],
    b: [f32; 2],
    down: [f32; 2],
}

/// The narrow passages, for the map as it was at `loaded`.
#[derive(Clone)]
struct Readouts {
    loaded: Option<u64>,
    /// Narrow walkable cells (map cells), drawn red.
    gaps: Option<egui::TextureHandle>,
    gap_cells: usize,
}

impl std::fmt::Debug for Readouts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Readouts")
            .field("loaded", &self.loaded)
            .field("gap_cells", &self.gap_cells)
            .finish()
    }
}

/// The walk between two starts (MCP's `map_info`).
#[derive(Debug, Clone)]
struct Walk {
    from: u8,
    to: u8,
    /// Metres walked, and as the crow flies; `None` when no way leads there.
    metres: Option<f32>,
    straight: f32,
}

/// sRGB stops of the levels' colours, low to high: a neutral warm grey that lightens as
/// the ground rises.
const LEVELS: [[f32; 3]; 9] = [
    [84.0, 81.0, 76.0],
    [110.0, 106.0, 98.0],
    [136.0, 130.0, 119.0],
    [160.0, 153.0, 140.0],
    [182.0, 175.0, 160.0],
    [201.0, 194.0, 179.0],
    [217.0, 211.0, 197.0],
    [230.0, 225.0, 212.0],
    [244.0, 241.0, 232.0],
];

/// The colour of ground at level `t` (fractional on ramps).
pub(super) fn level_color(t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, (LEVELS.len() - 1) as f32);
    let i = (t.floor() as usize).min(LEVELS.len() - 2);
    let f = t - i as f32;
    let (a, b) = (LEVELS[i], LEVELS[i + 1]);
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Pixels a cell for a map whose blocks are `side` per side.
fn per_cell(side: usize) -> usize {
    (BUDGET / side.max(1)).clamp(1, 4)
}

/// Contours every metre of height.
const CONTOUR: f32 = 1.0;
/// Ground steeper than this (rise per metre) is a cliff's face.
const STEEP: f32 = 1.2;

/// The picture's pixels in columns `i0..i1` and rows `j0..j1` drawn again.
fn paint(
    source: &Source,
    size: u32,
    area: Playable,
    per: usize,
    image: &mut ColorImage,
    (i0, j0, i1, j1): (usize, usize, usize, usize),
) {
    let side = source.blocks.side as usize;
    let n = side * per;
    let verts = source.vertices();
    let halo = MAP_HALO as f32;
    let vertex = |v: &[f32], x: usize, z: usize| v[z.min(verts - 1) * verts + x.min(verts - 1)];
    // The ground at pixel (i, j): its point within its cell, the level height and the
    // surface (shape included) there, and the surface's slope.
    let sample = |i: usize, j: usize| {
        let (cx, cz) = (i / per, j / per);
        let u = ((i % per) as f32 + 0.5) / per as f32;
        let v = ((j % per) as f32 + 0.5) / per as f32;
        let bilinear = |grid: &[f32]| {
            let (a, b, c, d) = (
                vertex(grid, cx, cz),
                vertex(grid, cx + 1, cz),
                vertex(grid, cx, cz + 1),
                vertex(grid, cx + 1, cz + 1),
            );
            let value = (a * (1.0 - u) + b * u) * (1.0 - v) + (c * (1.0 - u) + d * u) * v;
            let dx = (b - a) * (1.0 - v) + (d - c) * v;
            let dz = (c - a) * (1.0 - u) + (d - b) * u;
            (value, dx, dz)
        };
        let (level, lx, lz) = bilinear(&source.levels);
        let (lift, sx, sz) = bilinear(&source.shape);
        let (water, _, _) = bilinear(&source.water);
        (
            (cx, cz, u, v),
            level,
            level + lift,
            (lx + sx, lz + sz),
            water,
        )
    };
    let band = |h: f32| ((h + 0.01) / CONTOUR).floor() as i32;
    let srgb = |c: [f32; 3]| {
        Color32::from_rgb(
            c[0].round().clamp(0.0, 255.0) as u8,
            c[1].round().clamp(0.0, 255.0) as u8,
            c[2].round().clamp(0.0, 255.0) as u8,
        )
    };
    for j in j0..j1.min(n) {
        for i in i0..i1.min(n) {
            let ((cx, cz, u, v), level, surface, (gx, gz), water) = sample(i, j);
            let block = source.blocks.sample(cx as i32, cz as i32, u, v);
            let slope = (gx * gx + gz * gz).sqrt();
            let depth = water - surface;
            let mut color = match block.kind {
                BlockKind::Void => [13.0, 13.0, 15.0],
                BlockKind::Wall | BlockKind::Rock => {
                    let lift = f32::from(block.level) * 2.5;
                    [54.0 + lift, 54.0 + lift, 59.0 + lift]
                }
                BlockKind::Ice => [196.0, 210.0, 218.0],
                _ if depth > 0.02 => mix(
                    [104.0, 146.0, 178.0],
                    [30.0, 62.0, 98.0],
                    (depth / LEVEL_HEIGHT).clamp(0.0, 1.0),
                ),
                _ => level_color((level - BASE_HEIGHT) / LEVEL_HEIGHT),
            };
            let open = !block.kind.closed() && depth <= 0.02;
            if open && slope > STEEP {
                // A cliff's face: the ground below it, dark.
                color = level_color((level - BASE_HEIGHT) / LEVEL_HEIGHT - 0.5).map(|c| c * 0.42);
            } else if open {
                // Soft light from the north-west over the sculpted ground and ramps.
                let lit = -(gx + gz) * std::f32::consts::FRAC_1_SQRT_2;
                let shade = 1.0 + (lit * 0.35).clamp(-0.22, 0.18);
                color = color.map(|c| c * shade);
                // A thin contour where the surface crosses a metre to the next pixel.
                let crosses = [(i + 1, j), (i, j + 1)].iter().any(|&(a, b)| {
                    a < n && b < n && {
                        let (_, _, other, _, _) = sample(a, b);
                        band(other) != band(surface)
                    }
                });
                if crosses {
                    color = color.map(|c| c * 0.82);
                }
            }
            // Outside the playable area dimmed, the border round the map more.
            let (wx, wz) = (
                (i as f32 + 0.5) / per as f32 - halo,
                (j as f32 + 0.5) / per as f32 - halo,
            );
            let on_map = wx >= 0.0 && wz >= 0.0 && wx < size as f32 && wz < size as f32;
            if !on_map {
                color = color.map(|c| c * 0.38);
            } else if !area.contains(f64::from(wx), f64::from(wz)) {
                color = color.map(|c| c * 0.62);
            }
            image.pixels[j * n + i] = srgb(color);
        }
    }
}

/// The cells whose look `now` changes from `was` (`None`: none): those whose blocks or
/// any of whose vertices differ, two cells round (cuts take from their neighbours, and
/// a contour looks at the next pixel).
fn changed_cells(now: &Source, was: &Source) -> Option<(usize, usize, usize, usize)> {
    let side = now.blocks.side as usize;
    let verts = now.vertices();
    let mut changed: Option<(usize, usize, usize, usize)> = None;
    let mut grow = |x: usize, z: usize| {
        changed = Some(match changed {
            Some((x0, z0, x1, z1)) => (x0.min(x), z0.min(z), x1.max(x), z1.max(z)),
            None => (x, z, x, z),
        });
    };
    for z in 0..side {
        let row = z * side..(z + 1) * side;
        if now.blocks.columns[row.clone()] == was.blocks.columns[row.clone()] {
            continue;
        }
        for x in 0..side {
            if now.blocks.columns[z * side + x] != was.blocks.columns[z * side + x] {
                grow(x, z);
            }
        }
    }
    for z in 0..verts {
        let row = z * verts..(z + 1) * verts;
        let same = |a: &[f32], b: &[f32]| a[row.clone()] == b[row.clone()];
        if same(&now.levels, &was.levels)
            && same(&now.shape, &was.shape)
            && same(&now.water, &was.water)
        {
            continue;
        }
        for x in 0..verts {
            let k = z * verts + x;
            if now.levels[k] != was.levels[k]
                || now.shape[k] != was.shape[k]
                || now.water[k] != was.water[k]
            {
                grow(x.min(side - 1), z.min(side - 1));
                grow(x.saturating_sub(1), z.saturating_sub(1));
            }
        }
    }
    let (x0, z0, x1, z1) = changed?;
    Some((
        x0.saturating_sub(2),
        z0.saturating_sub(2),
        (x1 + 3).min(side),
        (z1 + 3).min(side),
    ))
}

/// The map sheet of `map` as Layout draws it, `per` pixels a cell, halo included (its
/// side is the blocks' side × `per`): levels, cliffs' faces, contours over the sculpted
/// ground and hills, ramps, water by depth (lakes and rivers too), rock and void. MCP's
/// `map_picture` draws on it. `None` for a map without blocks.
pub fn sheet(map: &UtcMap, per: usize) -> Option<ColorImage> {
    let source = Source::of(map)?;
    let n = source.blocks.side as usize * per;
    let mut image = ColorImage::new([n, n], vec![Color32::BLACK; n * n]);
    paint(
        &source,
        map.size,
        map.playable_area(),
        per.max(1),
        &mut image,
        (0, 0, n, n),
    );
    Some(image)
}

/// The tints Layout draws hills (raised) and hollows (sunk) in.
pub const HILL_TINTS: [[u8; 3]; 2] = [[232, 170, 92], [110, 150, 220]];

/// The picture of the session's map, drawn again where it changed since it was last
/// looked at.
fn picture(ctx: &egui::Context, session: &mut Session) -> Option<egui::TextureId> {
    let map = session.map.as_ref()?;
    let state = &mut session.blocks.layout;
    if let Some(p) = &state.picture
        && p.loaded == session.loaded_at
        && p.loaded.is_some()
    {
        return Some(p.texture.id());
    }
    let _span = tracing::info_span!("layout picture").entered();
    let source = Source::of(map)?;
    let (size, area) = (map.size, map.playable_area());
    let side = source.blocks.side as usize;
    let per = per_cell(side);
    let n = side * per;
    let options = egui::TextureOptions::LINEAR;
    let kept = state
        .picture
        .as_ref()
        .filter(|p| p.size == size && p.area == area && p.per == per && p.image.size == [n, n]);
    let (image, texture) = match kept {
        Some(p) => {
            let mut texture = p.texture.clone();
            let mut image = (*p.image).clone();
            if let Some((x0, z0, x1, z1)) = changed_cells(&source, &p.source) {
                let (i0, j0, i1, j1) = (x0 * per, z0 * per, x1 * per, z1 * per);
                paint(&source, size, area, per, &mut image, (i0, j0, i1, j1));
                let (w, h) = (i1 - i0, j1 - j0);
                let mut part = ColorImage::new([w, h], vec![Color32::BLACK; w * h]);
                for row in 0..h {
                    let from = (j0 + row) * n + i0;
                    part.pixels[row * w..(row + 1) * w]
                        .copy_from_slice(&image.pixels[from..from + w]);
                }
                texture.set_partial([i0, j0], part, options);
            }
            (image, texture)
        }
        None => {
            let mut image = ColorImage::new([n, n], vec![Color32::BLACK; n * n]);
            paint(&source, size, area, per, &mut image, (0, 0, n, n));
            let texture =
                ctx.load_texture(format!("layout {}", session.root), image.clone(), options);
            (image, texture)
        }
    };
    let id = texture.id();
    state.picture = Some(Picture {
        loaded: session.loaded_at,
        size,
        area,
        per,
        source: Arc::new(source),
        image: Arc::new(image),
        texture,
    });
    Some(id)
}

/// The cliffs of `blocks`: every metre of edge between ground of two depths where the
/// ground falls more than a step (`levels`, the level heights at the vertices), and
/// every cut's diagonal that does.
fn cliffs(blocks: &Blocks, levels: &[f32]) -> Vec<Cliff> {
    let side = blocks.side as i32;
    let verts = side + 1;
    let halo = MAP_HALO as f32;
    let h = |x: i32, z: i32| levels[(z.clamp(0, side) * verts + x.clamp(0, side)) as usize];
    let world = |x: i32, z: i32| [x as f32 - halo, z as f32 - halo];
    let mut out = Vec::new();
    let drop = 1.5;
    for z in 0..side {
        for x in 0..side {
            let here = blocks.at(x, z);
            // The edge to the east: (x + 1, z)–(x + 1, z + 1).
            if x + 1 < side {
                let (a, b) = (
                    blocks.sample(x, z, 0.999, 0.5),
                    blocks.sample(x + 1, z, 0.001, 0.5),
                );
                if a.depth() != b.depth() {
                    let top = (h(x + 1, z) + h(x + 1, z + 1)) / 2.0;
                    let (far, down) = if a.depth() > b.depth() {
                        ((h(x + 2, z) + h(x + 2, z + 1)) / 2.0, [1.0, 0.0])
                    } else {
                        ((h(x, z) + h(x, z + 1)) / 2.0, [-1.0, 0.0])
                    };
                    if top - far > drop {
                        out.push(Cliff {
                            a: world(x + 1, z),
                            b: world(x + 1, z + 1),
                            down,
                        });
                    }
                }
            }
            // The edge to the south: (x, z + 1)–(x + 1, z + 1).
            if z + 1 < side {
                let (a, b) = (
                    blocks.sample(x, z, 0.5, 0.999),
                    blocks.sample(x, z + 1, 0.5, 0.001),
                );
                if a.depth() != b.depth() {
                    let top = (h(x, z + 1) + h(x + 1, z + 1)) / 2.0;
                    let (far, down) = if a.depth() > b.depth() {
                        ((h(x, z + 2) + h(x + 1, z + 2)) / 2.0, [0.0, 1.0])
                    } else {
                        ((h(x, z) + h(x + 1, z)) / 2.0, [0.0, -1.0])
                    };
                    if top - far > drop {
                        out.push(Cliff {
                            a: world(x, z + 1),
                            b: world(x + 1, z + 1),
                            down,
                        });
                    }
                }
            }
            // A cut's diagonal.
            if let Some((cx, cz)) = here.cut.corner() {
                let u = if cx > 0 { 0.9 } else { 0.1 };
                let v = if cz > 0 { 0.9 } else { 0.1 };
                let fill = blocks.sample(x, z, u, v);
                let kept = Block {
                    cut: canopy_content::map::blocks::Cut::None,
                    ..here
                };
                if fill.depth() != kept.depth() {
                    // The cut corner's vertex and the one across from it.
                    let corner = (x + i32::from(cx > 0), z + i32::from(cz > 0));
                    let across = (x + i32::from(cx < 0), z + i32::from(cz < 0));
                    if (h(corner.0, corner.1) - h(across.0, across.1)).abs() > drop {
                        let s = std::f32::consts::FRAC_1_SQRT_2;
                        let toward = [cx as f32 * s, cz as f32 * s];
                        let down = if fill.depth() < kept.depth() {
                            toward
                        } else {
                            [-toward[0], -toward[1]]
                        };
                        out.push(Cliff {
                            a: world(across.0, corner.1),
                            b: world(corner.0, across.1),
                            down,
                        });
                    }
                }
            }
        }
    }
    out
}

/// The view's navigation: pan with the middle or right button or Space and the left,
/// zoom to the pointer with the wheel, the arrows glide (unless they nudge a selection),
/// 0 fits; only while the pointer works in the sheet (`active`: not the split view's
/// other pane). Whether this frame's left drag pans (the tools leave it alone).
#[allow(clippy::too_many_arguments)]
pub fn navigate(
    input: &egui::InputState,
    response: &egui::Response,
    rect: Rect,
    layout: &mut Layout,
    size: u32,
    arrows: bool,
    active: bool,
) -> bool {
    let typing = response.ctx.egui_wants_keyboard_input();
    if !layout.fitted || std::mem::take(&mut layout.fit) {
        layout.plan = Plan::fit(size, rect);
        layout.fitted = true;
    }
    let plan = &mut layout.plan;
    let space = input.key_down(egui::Key::Space) && !typing && active;
    let panning = active
        && (response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (space && response.dragged_by(egui::PointerButton::Primary)));
    if panning {
        let d = response.drag_delta();
        plan.centre[0] -= d.x / plan.scale;
        plan.centre[1] -= d.y / plan.scale;
    }
    if active && response.hovered() {
        let scroll = input.smooth_scroll_delta.y;
        if scroll != 0.0
            && let Some(p) = response.hover_pos()
        {
            let at = plan.to_world(rect, p);
            plan.scale = (plan.scale * (scroll * 0.002).exp()).clamp(FARTHEST, NEAREST);
            // The point under the pointer stays under it.
            let moved = plan.to_world(rect, p);
            plan.centre[0] += at[0] - moved[0];
            plan.centre[1] += at[1] - moved[1];
        }
        if !typing {
            if input.key_pressed(egui::Key::Num0) {
                *plan = Plan::fit(size, rect);
            }
            let speed = 600.0 / plan.scale * input.stable_dt;
            for (key, dx, dz) in [
                (egui::Key::ArrowLeft, -1.0, 0.0),
                (egui::Key::ArrowRight, 1.0, 0.0),
                (egui::Key::ArrowUp, 0.0, -1.0),
                (egui::Key::ArrowDown, 0.0, 1.0),
            ] {
                if arrows && input.key_down(key) {
                    plan.centre[0] += dx * speed;
                    plan.centre[1] += dz * speed;
                    response.ctx.request_repaint();
                }
            }
        }
    }
    let margin = 64.0;
    let s = size as f32;
    plan.centre = [
        plan.centre[0].clamp(-margin, s + margin),
        plan.centre[1].clamp(-margin, s + margin),
    ];
    space
}

/// A player's colour from the scene's, or a plain one.
fn player_color(colors: &[[f32; 3]], player: u8) -> Color32 {
    let c = colors
        .get(usize::from(player.saturating_sub(1)) % colors.len().max(1))
        .copied()
        .unwrap_or([0.85, 0.85, 0.85]);
    egui::Rgba::from_rgb(c[0], c[1], c[2]).into()
}

const GOLD: Color32 = Color32::from_rgb(255, 214, 120);
const AMBER: Color32 = Color32::from_rgb(244, 178, 60);
const CREEP: Color32 = Color32::from_rgb(224, 90, 79);
const SAND: Color32 = Color32::from_rgb(214, 204, 178);
const INK: Color32 = Color32::from_rgb(24, 24, 27);

/// Draws the map sheet into `rect`: the picture, the grid when near, the cliffs, the
/// ramps, the mirror's axis, the readouts and the placements. The tools draw over it.
pub fn draw(
    ctx: &egui::Context,
    painter: &egui::Painter,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    rect: Rect,
) {
    let _span = tracing::info_span!("layout_draw").entered();
    painter.rect_filled(rect, 0, BG);
    let Some(texture) = picture(ctx, session) else {
        return;
    };
    let Some(map) = session.map.as_ref() else {
        return;
    };
    let plan = session.blocks.layout.plan;
    let size = map.size as f32;
    let halo = MAP_HALO as f32;
    let at = |p: [f32; 2]| plan.to_screen(rect, p);
    // The picture covers the map and its border.
    let picture_rect = Rect::from_min_max(at([-halo, -halo]), at([size + halo, size + halo]));
    painter.image(
        texture,
        picture_rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    let seen = Rect::from_min_max(
        {
            let p = plan.to_world(rect, rect.min);
            pos2(p[0], p[1])
        },
        {
            let p = plan.to_world(rect, rect.max);
            pos2(p[0], p[1])
        },
    );
    // The grid: each metre and the building lattice's 4 m, when near.
    if plan.scale >= 9.0 {
        let (x0, x1) = (
            seen.left().floor().max(-halo) as i32,
            seen.right().ceil().min(size + halo) as i32,
        );
        let (z0, z1) = (
            seen.top().floor().max(-halo) as i32,
            seen.bottom().ceil().min(size + halo) as i32,
        );
        for x in x0..=x1 {
            let alpha = if x.rem_euclid(4) == 0 { 40 } else { 16 };
            painter.vline(
                at([x as f32, 0.0]).x,
                at([0.0, z0 as f32]).y..=at([0.0, z1 as f32]).y,
                Stroke::new(1.0, Color32::from_black_alpha(alpha)),
            );
        }
        for z in z0..=z1 {
            let alpha = if z.rem_euclid(4) == 0 { 40 } else { 16 };
            painter.hline(
                at([x0 as f32, 0.0]).x..=at([x1 as f32, 0.0]).x,
                at([0.0, z as f32]).y,
                Stroke::new(1.0, Color32::from_black_alpha(alpha)),
            );
        }
    }
    // The cliffs: crisp lines along their tops with hachures down their faces, when near
    // enough for a metre to show (the picture draws them farther out).
    let edges = match &session.blocks.layout.cliffs {
        Some((loaded, edges)) if *loaded == session.loaded_at => edges.clone(),
        _ => {
            let _span = tracing::info_span!("layout cliffs").entered();
            let made = session.blocks.layout.picture.as_ref().map_or_else(
                || Arc::new(Edges::default()),
                |p| {
                    Arc::new(Edges {
                        cliffs: cliffs(&p.source.blocks, &p.source.levels),
                        ramps: ramp_arrows(&p.source.blocks),
                    })
                },
            );
            session.blocks.layout.cliffs = Some((session.loaded_at, made.clone()));
            made
        }
    };
    if plan.scale >= 2.5 {
        let near = seen.expand(2.0);
        let line = Stroke::new((plan.scale * 0.22).clamp(1.2, 2.4), INK);
        let tick = Stroke::new(
            (plan.scale * 0.12).clamp(1.0, 1.6),
            INK.gamma_multiply(0.85),
        );
        let length = 0.55;
        for c in &edges.cliffs {
            if !near.contains(pos2(c.a[0], c.a[1])) {
                continue;
            }
            painter.line_segment([at(c.a), at(c.b)], line);
            let mid = [(c.a[0] + c.b[0]) / 2.0, (c.a[1] + c.b[1]) / 2.0];
            let end = [mid[0] + c.down[0] * length, mid[1] + c.down[1] * length];
            painter.line_segment([at(mid), at(end)], tick);
        }
    }
    // The outlines' curves (the Outlines tool draws its own, with handles), a lake's in
    // blue.
    if session.blocks.tool != super::BlockTool::Outline
        && let Some(p) = &session.blocks.layout.picture
    {
        for o in &p.source.blocks.outlines {
            let mut points: Vec<Pos2> = o
                .curve()
                .iter()
                .map(|q| at([q.p[0] as f32, q.p[1] as f32]))
                .collect();
            if let Some(&first) = points.first() {
                points.push(first);
                let color = if o.kind == canopy_content::map::outline::OutlineKind::Water {
                    Color32::from_rgba_unmultiplied(170, 210, 245, 170)
                } else {
                    Color32::from_white_alpha(150)
                };
                painter.add(Shape::line(points, Stroke::new(1.5, color)));
            }
        }
    }
    // The old ramps of blocks: an arrow down each.
    for (a, b) in &edges.ramps {
        let (p, q) = (at(*a), at(*b));
        painter.arrow(p, q - p, Stroke::new(4.0, Color32::from_black_alpha(140)));
        painter.arrow(p, q - p, Stroke::new(2.0, Color32::WHITE));
    }
    // The curves (D191): hills as soft tinted areas with their heights, rivers' flow and
    // waterfalls.
    if let Some(p) = &session.blocks.layout.picture {
        curves(painter, plan, rect, seen, &p.source.blocks);
    }
    // The ramps, placed and on outlines (D191): their walkable middle as a band, an arrow
    // down their fall.
    if let Some(p) = &session.blocks.layout.picture {
        let blocks = &p.source.blocks;
        let to_screen = |p: [f32; 2]| Some(at(p));
        for laid in blocks.laid_ramps() {
            band(
                painter,
                &to_screen,
                &laid.frame,
                Color32::from_white_alpha(28),
                Stroke::new(1.5, Color32::from_white_alpha(170)),
            );
        }
    }
    // The mirror: its axis or middle.
    let axis = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 214, 120, 110));
    match session.blocks.symmetry {
        Symmetry::MirrorX => {
            painter.vline(
                at([size / 2.0, 0.0]).x,
                at([0.0, 0.0]).y..=at([0.0, size]).y,
                axis,
            );
        }
        Symmetry::MirrorZ => {
            painter.hline(
                at([0.0, 0.0]).x..=at([size, 0.0]).x,
                at([0.0, size / 2.0]).y,
                axis,
            );
        }
        Symmetry::Point => {
            let c = at([size / 2.0, size / 2.0]);
            painter.line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], axis);
            painter.line_segment([c - vec2(0.0, 8.0), c + vec2(0.0, 8.0)], axis);
            painter.circle_stroke(c, 5.0, axis);
        }
        Symmetry::None => {}
    }
    readouts(painter, session, content, rect);
    let Some(map) = session.map.as_ref() else {
        return;
    };
    placements(painter, session, map, content, rect);
    measure(painter, session, content, rect);
}

/// A ramp's walkable middle as a band (`fill`, edged with `stroke`) with an arrow down its
/// fall, through `to_screen`.
pub fn band(
    painter: &egui::Painter,
    to_screen: &dyn Fn([f32; 2]) -> Option<Pos2>,
    f: &canopy_content::map::ramp::Frame,
    fill: Color32,
    stroke: Stroke,
) {
    let corners: Vec<Pos2> = [
        f.world(-f.cut, -f.half),
        f.world(f.front(), -f.half),
        f.world(f.front(), f.half),
        f.world(-f.cut, f.half),
    ]
    .into_iter()
    .filter_map(to_screen)
    .collect();
    if corners.len() < 4 {
        return;
    }
    painter.add(Shape::convex_polygon(corners, fill, stroke));
    let (from, to) = (
        f.world(-f.cut + 0.2 * f.length, 0.0),
        f.world(-f.cut + 0.8 * f.length, 0.0),
    );
    if let (Some(p), Some(q)) = (to_screen(from), to_screen(to)) {
        painter.arrow(p, q - p, Stroke::new(4.0, Color32::from_black_alpha(140)));
        painter.arrow(p, q - p, Stroke::new(2.0, Color32::WHITE));
    }
}

/// Spans of the area inside closed curve `curve`, row by row about `step` metres apart:
/// (z, x from, x to), and the rows' spacing.
fn spans(curve: &[canopy_content::map::outline::Sample], step: f32) -> (Vec<(f32, f32, f32)>, f32) {
    let (mut z0, mut z1) = (f64::MAX, f64::MIN);
    for s in curve {
        z0 = z0.min(s.p[1]);
        z1 = z1.max(s.p[1]);
    }
    let n = curve.len();
    let mut out = Vec::new();
    if n < 3 {
        return (out, step);
    }
    let step = f64::from(step).max((z1 - z0) / 400.0);
    let mut z = z0 + step / 2.0;
    let mut xs = Vec::new();
    while z < z1 {
        xs.clear();
        for k in 0..n {
            let (a, b) = (curve[k].p, curve[(k + 1) % n].p);
            if (a[1] > z) != (b[1] > z) {
                xs.push(a[0] + (z - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
            }
        }
        xs.sort_by(f64::total_cmp);
        for pair in xs.chunks_exact(2) {
            out.push((z as f32, pair[0] as f32, pair[1] as f32));
        }
        z += step;
    }
    (out, step as f32)
}

/// Hills raise the ground warm, hollows sink it cool.
const HILL: Color32 = Color32::from_rgb(HILL_TINTS[0][0], HILL_TINTS[0][1], HILL_TINTS[0][2]);
const HOLLOW: Color32 = Color32::from_rgb(HILL_TINTS[1][0], HILL_TINTS[1][1], HILL_TINTS[1][2]);
const FOAM: Color32 = Color32::from_rgb(244, 248, 252);

/// The hills and rivers (D191) over the map sheet: each hill a soft tinted area with its
/// height, each river's flow as arrows downstream and its waterfalls as white bars across
/// it.
fn curves(painter: &egui::Painter, plan: Plan, rect: Rect, seen: Rect, blocks: &Blocks) {
    let at = |p: [f32; 2]| plan.to_screen(rect, p);
    let near = seen.expand(8.0);
    for hill in &blocks.curves.hills {
        let curve = canopy_content::map::outline::sample(&hill.points, &hill.sharp, true);
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for s in &curve {
            lo = [lo[0].min(s.p[0] as f32), lo[1].min(s.p[1] as f32)];
            hi = [hi[0].max(s.p[0] as f32), hi[1].max(s.p[1] as f32)];
        }
        if curve.len() < 3
            || !near.intersects(Rect::from_min_max(pos2(lo[0], lo[1]), pos2(hi[0], hi[1])))
        {
            continue;
        }
        let tint = if hill.height >= 0.0 { HILL } else { HOLLOW };
        let strength = (hill.height.abs() / 6.0).clamp(0.5, 1.0);
        let mut mesh = egui::Mesh::default();
        let fill = tint.gamma_multiply(0.32 * strength);
        let (rows, step) = spans(&curve, 1.5 / plan.scale);
        for (z, x0, x1) in rows {
            let r = Rect::from_min_max(at([x0, z - step / 2.0]), at([x1, z + step / 2.0]));
            mesh.add_colored_rect(r, fill);
        }
        painter.add(mesh);
        let mut line: Vec<Pos2> = curve
            .iter()
            .map(|s| at([s.p[0] as f32, s.p[1] as f32]))
            .collect();
        line.push(line[0]);
        painter.extend(Shape::dashed_line(
            &line,
            Stroke::new(1.2, tint.gamma_multiply(0.85)),
            6.0,
            4.0,
        ));
        let middle = at([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]);
        let label = format!("{:+.1} m", hill.height);
        let galley = painter.layout_no_wrap(label, FontId::proportional(11.0), INK);
        let pill = Rect::from_center_size(middle, galley.size() + vec2(10.0, 4.0));
        painter.rect_filled(pill, 4, tint.gamma_multiply(0.9));
        painter.galley(pill.center() - galley.size() / 2.0, galley, INK);
    }
    for river in &blocks.curves.rivers {
        let course = river.course();
        if course.len() < 2
            || !course
                .iter()
                .any(|r| near.contains(pos2(r.p[0] as f32, r.p[1] as f32)))
        {
            continue;
        }
        // Waterfalls: white bars across the river where it falls.
        let bar = Stroke::new((plan.scale * 0.5).clamp(1.5, 4.0), FOAM);
        for (k, r) in course.iter().enumerate() {
            if !r.falls || k % 2 == 1 {
                continue;
            }
            let (dx, dz) = (r.dir[0] as f32, r.dir[1] as f32);
            let (nx, nz) = (-dz, dx);
            let (p, q) = ([r.p[0] as f32, r.p[1] as f32], r.half as f32);
            painter.line_segment(
                [
                    at([p[0] - nx * q, p[1] - nz * q]),
                    at([p[0] + nx * q, p[1] + nz * q]),
                ],
                bar,
            );
        }
        // Flow: an arrow downstream every so often (at least 70 points apart), none on or
        // just below a fall.
        let spacing = f64::from((70.0 / plan.scale).max(10.0));
        let mut run = spacing / 2.0;
        for k in 1..course.len() {
            let (a, b) = (course[k - 1].p, course[k].p);
            run += ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            let r = &course[k];
            if run < spacing || r.falls || r.below_falls < 2.0 {
                continue;
            }
            run = 0.0;
            let length = (r.half as f32 * 1.2).clamp(1.5, (26.0 / plan.scale).max(1.5));
            let (dx, dz) = (r.dir[0] as f32, r.dir[1] as f32);
            let p = [r.p[0] as f32, r.p[1] as f32];
            let (from, to) = (
                at([p[0] - dx * length / 2.0, p[1] - dz * length / 2.0]),
                at([p[0] + dx * length / 2.0, p[1] + dz * length / 2.0]),
            );
            painter.arrow(
                from,
                to - from,
                Stroke::new(3.0, Color32::from_rgba_unmultiplied(20, 40, 70, 140)),
            );
            painter.arrow(
                from,
                to - from,
                Stroke::new(1.5, Color32::from_rgb(210, 232, 250)),
            );
        }
    }
}

/// The placements as a map sheet shows them: bases whole, starts as numbered discs in
/// their players' colours, buildings and resource nodes by their footprints, units as
/// dots, camps ringed.
fn placements(
    painter: &egui::Painter,
    session: &Session,
    map: &UtcMap,
    content: Option<&canopy_content::Content>,
    rect: Rect,
) {
    let plan = session.blocks.layout.plan;
    let at = |x: f64, z: f64| plan.to_screen(rect, [x as f32, z as f32]);
    let colors = session
        .scene
        .as_ref()
        .map(|s| s.colors.clone())
        .unwrap_or_default();
    let members: Vec<String> = map
        .camps
        .iter()
        .flat_map(|c| c.members.iter().map(|m| m.to_string()))
        .collect();
    // Camps: a ring round their members.
    for camp in &map.camps {
        let spots: Vec<(f64, f64)> = camp
            .members
            .iter()
            .filter_map(|m| map.entities.iter().find(|e| e.id == m.as_str()))
            .map(|e| (e.position.x, e.position.y))
            .collect();
        if spots.is_empty() {
            continue;
        }
        let n = spots.len() as f64;
        let (cx, cz) = spots
            .iter()
            .fold((0.0, 0.0), |a, s| (a.0 + s.0 / n, a.1 + s.1 / n));
        let reach = spots
            .iter()
            .map(|s| ((s.0 - cx).powi(2) + (s.1 - cz).powi(2)).sqrt())
            .fold(0.0, f64::max)
            + 2.5;
        painter.circle(
            at(cx, cz),
            reach as f32 * plan.scale,
            CREEP.gamma_multiply(0.12),
            Stroke::new(1.5, CREEP),
        );
    }
    // Entities by their footprints (buildings, nodes) or as dots (units).
    for e in &map.entities {
        let id = e.id.as_str();
        let definition = content.and_then(|c| c.definition(e.definition.as_str()));
        let color = match e.owner {
            canopy_content::placement::Owner::Player(slot) => player_color(&colors, slot + 1),
            _ if map.base_of(id).is_some() => GOLD,
            _ if members.iter().any(|m| m == id) => CREEP,
            _ if definition.is_some_and(|d| d.kind == canopy_content::game::Kind::Resource) => {
                AMBER
            }
            _ => SAND,
        };
        let p = at(e.position.x, e.position.y);
        match definition.and_then(|d| d.footprint.as_ref()) {
            Some(f) => {
                let r =
                    Rect::from_center_size(p, vec2(f.width as f32, f.depth as f32) * plan.scale);
                if f.round() {
                    painter.circle(
                        p,
                        r.width() / 2.0,
                        color.gamma_multiply(0.55),
                        Stroke::new(1.0, INK),
                    );
                } else {
                    painter.rect(
                        r,
                        1,
                        color.gamma_multiply(0.55),
                        Stroke::new(1.0, INK),
                        egui::StrokeKind::Middle,
                    );
                }
            }
            None => {
                let r = definition
                    .and_then(|d| d.dimensions.as_ref())
                    .map_or(0.6, |d| d.radius as f32);
                painter.circle(p, (r * plan.scale).max(2.5), color, Stroke::new(1.0, INK));
            }
        }
    }
    // Bases whole (D167): the hall spot, the fruit, its gnaw spots.
    if let Some(content) = content {
        let to_screen = |q: Vec3| Some(plan.to_screen(rect, [q.x, q.z]));
        let ground = |_: f32, _: f32| 0.0;
        for base in &map.bases {
            let color = match base.player {
                Some(p) => player_color(&colors, p),
                None => GOLD,
            };
            super::bases::draw(painter, &to_screen, &ground, content, base, color);
        }
    }
    // Starts: a disc in the player's colour with its number.
    for s in &map.player_starts {
        let p = at(s.x, s.z);
        let r = (3.5 * plan.scale).clamp(8.0, 22.0);
        painter.circle(p, r, player_color(&colors, s.player), Stroke::new(2.0, INK));
        painter.text(
            p,
            Align2::CENTER_CENTER,
            s.player.to_string(),
            FontId::proportional((r * 1.1).clamp(10.0, 18.0)),
            Color32::WHITE,
        );
    }
}

/// The narrow passages, red.
fn readouts(
    painter: &egui::Painter,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    rect: Rect,
) {
    let state = &session.blocks.layout;
    if !state.gaps {
        return;
    }
    let Some(content) = content else {
        return;
    };
    if state
        .readouts
        .as_ref()
        .is_none_or(|r| r.loaded != session.loaded_at)
    {
        let _span = tracing::info_span!("layout readouts").entered();
        let Some(terrain) = super::sim_terrain(session, content) else {
            return;
        };
        let widest = widest_unit(content);
        let narrow = narrow_cells(&terrain, widest);
        let side = terrain.size() as usize;
        let count = narrow.iter().filter(|&&n| n).count();
        let image = ColorImage::new(
            [side, side],
            narrow
                .iter()
                .map(|&n| {
                    if n {
                        Color32::from_rgba_unmultiplied(235, 60, 50, 190)
                    } else {
                        Color32::TRANSPARENT
                    }
                })
                .collect(),
        );
        let gaps = painter.ctx().load_texture(
            format!("layout gaps {}", session.root),
            image,
            egui::TextureOptions::NEAREST,
        );
        session.blocks.layout.readouts = Some(Readouts {
            loaded: session.loaded_at,
            gaps: Some(gaps),
            gap_cells: count,
        });
    }
    let state = &session.blocks.layout;
    let Some(r) = &state.readouts else {
        return;
    };
    let Some(map) = session.map.as_ref() else {
        return;
    };
    let plan = state.plan;
    let size = map.size as f32;
    let at = |p: [f32; 2]| plan.to_screen(rect, p);
    if let Some(texture) = &r.gaps {
        painter.image(
            texture.id(),
            Rect::from_min_max(at([0.0, 0.0]), at([size, size])),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    {
        let text = format!(
            "{} cells narrower than the widest unit ({:.1} m)",
            r.gap_cells,
            widest_unit(content)
        );
        painter.text(
            rect.left_bottom() + vec2(80.0, -16.0),
            Align2::LEFT_BOTTOM,
            text,
            FontId::proportional(12.0),
            Color32::from_rgb(240, 120, 110),
        );
    }
}

/// The most narrow passages [`readouts_json`] lists, the largest first.
const PASSAGES_LISTED: usize = 20;

/// The Layout readouts as MCP's `map_info` gives them, from the same code the view
/// draws: the passages narrower than the widest unit (each a joined patch of narrow
/// cells: its middle, its box and its cells) and the walk between each start and the next.
pub fn readouts_json(
    terrain: &canopy_sim::terrain::Terrain,
    map: &UtcMap,
    content: &canopy_content::Content,
) -> serde_json::Value {
    use serde_json::json;
    let widest = widest_unit(content);
    let narrow = narrow_cells(terrain, widest);
    let side = terrain.size() as usize;
    let mut seen = vec![false; narrow.len()];
    let mut passages: Vec<(usize, [usize; 4], [f64; 2])> = Vec::new();
    for start in 0..narrow.len() {
        if !narrow[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let (mut count, mut sx, mut sz) = (0usize, 0.0f64, 0.0f64);
        let mut bounds = [usize::MAX, usize::MAX, 0, 0];
        while let Some(k) = stack.pop() {
            let (x, z) = (k % side, k / side);
            count += 1;
            sx += x as f64 + 0.5;
            sz += z as f64 + 0.5;
            bounds = [
                bounds[0].min(x),
                bounds[1].min(z),
                bounds[2].max(x),
                bounds[3].max(z),
            ];
            for dz in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (nx, nz) = (x as i64 + dx, z as i64 + dz);
                    if nx < 0 || nz < 0 || nx >= side as i64 || nz >= side as i64 {
                        continue;
                    }
                    let n = nz as usize * side + nx as usize;
                    if narrow[n] && !seen[n] {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
        }
        passages.push((count, bounds, [sx / count as f64, sz / count as f64]));
    }
    let cells: usize = passages.iter().map(|p| p.0).sum();
    let total = passages.len();
    passages.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let listed: Vec<serde_json::Value> = passages
        .iter()
        .take(PASSAGES_LISTED)
        .map(|(count, b, m)| {
            json!({
                "at": [(m[0] * 10.0).round() / 10.0, (m[1] * 10.0).round() / 10.0],
                "from": [b[0], b[1]],
                "to": [b[2] + 1, b[3] + 1],
                "cells": count,
            })
        })
        .collect();
    let walks: Vec<serde_json::Value> = walks(terrain, map)
        .iter()
        .map(|w| {
            json!({
                "from": w.from,
                "to": w.to,
                "metres": w.metres.map(|m| m.round()),
                "straight": w.straight.round(),
            })
        })
        .collect();
    json!({
        "widestUnit": (widest * 10.0).round() / 10.0,
        "narrowCells": cells,
        "narrowPassages": total,
        "passages": listed,
        "walks": walks,
        "note": "passages: walkable ground narrower than the widest unit, the largest first (at most 20); walks: the shortest walk between each start and the next, metres, and as the crow flies (null metres: no way through)",
    })
}

/// The widest unit's body across, metres.
fn widest_unit(content: &canopy_content::Content) -> f32 {
    content
        .definitions
        .iter()
        .filter(|d| d.kind == canopy_content::game::Kind::Unit)
        .filter_map(|d| d.dimensions.as_ref())
        .map(|d| d.radius as f32 * 2.0)
        .fold(1.0, f32::max)
}

/// The walkable cells of `terrain` that lie in a passage narrower than `width` metres:
/// the walkable run through them (without a steep step) across one axis is that short
/// while along the other it is not, so a corridor counts and a nook in a cliff's
/// staircase does not. A corridor at 45° is found by both axes, each √2 its width.
fn narrow_cells(terrain: &canopy_sim::terrain::Terrain, width: f32) -> Vec<bool> {
    let side = terrain.size() as i64;
    let n = (side * side) as usize;
    let walkable = terrain.walkable_cells();
    let steep = terrain.steep_edges();
    let open = |x: i64, z: i64| {
        x >= 0 && z >= 0 && x < side && z < side && walkable[(z * side + x) as usize]
    };
    // A step from (x, z) by (dx, dz) to an open cell over no steep edge.
    let step = |x: i64, z: i64, dx: i64, dz: i64| {
        let (nx, nz) = (x + dx, z + dz);
        open(nx, nz) && !steep.entered(nx as usize, nz as usize, dx as i32, dz as i32)
    };
    // The walkable run through every cell along each axis, metres.
    let runs = |dx: i64, dz: i64| {
        let mut run = vec![0u32; n];
        for z in 0..side {
            for x in 0..side {
                let k = (z * side + x) as usize;
                if run[k] != 0 || !open(x, z) {
                    continue;
                }
                let (mut sx, mut sz) = (x, z);
                while step(sx, sz, -dx, -dz) {
                    sx -= dx;
                    sz -= dz;
                }
                let mut cells = vec![(sx, sz)];
                let (mut ex, mut ez) = (sx, sz);
                while step(ex, ez, dx, dz) {
                    ex += dx;
                    ez += dz;
                    cells.push((ex, ez));
                }
                let length = cells.len() as u32;
                for (rx, rz) in cells {
                    run[(rz * side + rx) as usize] = length;
                }
            }
        }
        run
    };
    let (across, down) = (runs(1, 0), runs(0, 1));
    (0..n)
        .map(|k| {
            let (a, d) = (across[k] as f32, down[k] as f32);
            a > 0.0 && ((a < width && d >= width * 2.0) || (d < width && a >= width * 2.0))
        })
        .collect()
}

/// Each player's start: the starts, and the main bases of players without one, by player.
fn starts(map: &UtcMap) -> Vec<(u8, f64, f64)> {
    let mut s: Vec<(u8, f64, f64)> = map
        .player_starts
        .iter()
        .map(|s| (s.player, s.x, s.z))
        .collect();
    for b in &map.bases {
        if let Some(p) = b.player
            && s.iter().all(|t| t.0 != p)
        {
            s.push((p, b.x, b.z));
        }
    }
    s.sort_by_key(|t| t.0);
    s
}

/// The walks between each start and the next: the shortest way over walkable cells (eight
/// ways, no steep step, no corner cut), its length and the straight distance.
fn walks(terrain: &canopy_sim::terrain::Terrain, map: &UtcMap) -> Vec<Walk> {
    let mut out = Vec::new();
    for pair in starts(map).windows(2) {
        let ((a, ax, az), (b, bx, bz)) = (pair[0], pair[1]);
        let straight = ((ax - bx).powi(2) + (az - bz).powi(2)).sqrt() as f32;
        let metres = shortest(terrain, (ax, az), &[(bx, bz)])
            .pop()
            .flatten()
            .map(|(m, _)| m);
        out.push(Walk {
            from: a,
            to: b,
            metres,
            straight,
        });
    }
    out
}

/// The nearest walkable cell to (`x`, `z`) within a few cells.
fn walkable_near(terrain: &canopy_sim::terrain::Terrain, x: f64, z: f64) -> Option<(i64, i64)> {
    let (cx, cz) = (x.floor() as i64, z.floor() as i64);
    (0..24i64).find_map(|r| {
        (-r..=r)
            .flat_map(|dz| (-r..=r).map(move |dx| (dx, dz)))
            .filter(|(dx, dz)| dx.abs() == r || dz.abs() == r)
            .map(|(dx, dz)| (cx + dx, cz + dz))
            .find(|&(x, z)| terrain.cell(x, z).is_some_and(|c| terrain.walkable(c)))
    })
}

/// The shortest walks from `a` to each of `goals` (world points): each one's length in
/// metres and its path (world points at the cells' middles), `None` where no way leads.
fn shortest(
    terrain: &canopy_sim::terrain::Terrain,
    a: (f64, f64),
    goals: &[(f64, f64)],
) -> Vec<Option<(f32, Vec<[f32; 2]>)>> {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let _span = tracing::info_span!("layout_walks", goals = goals.len()).entered();
    let side = terrain.size() as i64;
    let index = |x: i64, z: i64| (z * side + x) as usize;
    let Some(start) = walkable_near(terrain, a.0, a.1) else {
        return vec![None; goals.len()];
    };
    let targets: Vec<Option<usize>> = goals
        .iter()
        .map(|g| walkable_near(terrain, g.0, g.1).map(|(x, z)| index(x, z)))
        .collect();
    let n = (side * side) as usize;
    let walkable = terrain.walkable_cells();
    let steep = terrain.steep_edges();
    let open = |x: i64, z: i64| x >= 0 && z >= 0 && x < side && z < side && walkable[index(x, z)];
    let step = |x: i64, z: i64, dx: i64, dz: i64| {
        open(x + dx, z + dz)
            && !steep.entered((x + dx) as usize, (z + dz) as usize, dx as i32, dz as i32)
    };
    // Costs in tenths of a millimetre: a straight step 10 000, a diagonal 14 142.
    let mut cost = vec![u64::MAX; n];
    let mut from = vec![u32::MAX; n];
    let mut done = vec![false; n];
    let mut left = targets.iter().flatten().count();
    let mut queue = BinaryHeap::new();
    cost[index(start.0, start.1)] = 0;
    queue.push(Reverse((0u64, index(start.0, start.1) as u32)));
    while let Some(Reverse((c, k))) = queue.pop() {
        let k = k as usize;
        if c > cost[k] || done[k] {
            continue;
        }
        done[k] = true;
        left = left.saturating_sub(targets.iter().filter(|t| **t == Some(k)).count());
        if left == 0 {
            break;
        }
        let (x, z) = ((k as i64) % side, (k as i64) / side);
        for (dx, dz) in [
            (1i64, 0i64),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            let diagonal = dx != 0 && dz != 0;
            if !step(x, z, dx, dz) || (diagonal && !(step(x, z, dx, 0) && step(x, z, 0, dz))) {
                continue;
            }
            let next = index(x + dx, z + dz);
            let c2 = c + if diagonal { 14_142 } else { 10_000 };
            if c2 < cost[next] {
                cost[next] = c2;
                from[next] = k as u32;
                queue.push(Reverse((c2, next as u32)));
            }
        }
    }
    targets
        .iter()
        .map(|t| {
            let target = (*t)?;
            if cost[target] == u64::MAX {
                return None;
            }
            let mut path = Vec::new();
            let mut k = target;
            loop {
                let (x, z) = ((k as i64) % side, (k as i64) / side);
                path.push([x as f32 + 0.5, z as f32 + 0.5]);
                if from[k] == u32::MAX {
                    break;
                }
                k = from[k] as usize;
            }
            path.reverse();
            // Every fourth point is plenty to draw.
            let last = path.last().copied();
            let mut thin: Vec<[f32; 2]> = path.iter().step_by(4).copied().collect();
            if let Some(l) = last
                && thin.last() != Some(&l)
            {
                thin.push(l);
            }
            Some((cost[target] as f32 / 10_000.0, thin))
        })
        .collect()
}

/// The most places Measure measures between (the first selected).
const MEASURED: usize = 6;

/// A hero's speed, metres a second: the middle of the content's heroes' movement speeds
/// (the lower middle of an even count); `None` without a hero that walks.
pub fn hero_speed(content: &canopy_content::Content) -> Option<f32> {
    let mut speeds: Vec<f64> = content
        .definitions
        .iter()
        .filter(|d| d.kind == canopy_content::game::Kind::Unit && d.is_hero())
        .filter_map(|d| d.behaviors.movement.as_ref())
        .map(|m| m.speed)
        .filter(|s| *s > 0.0)
        .collect();
    speeds.sort_by(f64::total_cmp);
    speeds
        .get(speeds.len().saturating_sub(1) / 2)
        .map(|s| *s as f32)
}

/// Seconds as m:ss.
pub fn clock(seconds: f32) -> String {
    let s = seconds.max(0.0).round() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// A walk's length and its time at `speed` (metres a second), as Measure labels it.
pub fn walk_label(metres: Option<f32>, speed: Option<f32>) -> String {
    match (metres, speed) {
        (Some(m), Some(v)) => format!("{m:.0} m · Walk time {}", clock(m / v)),
        (Some(m), None) => format!("{m:.0} m"),
        (None, _) => "No way through".to_string(),
    }
}

/// What a selected thing is called in Measure's labels.
fn place_name(
    map: &UtcMap,
    content: &canopy_content::Content,
    kind: super::Picked,
    id: &str,
) -> String {
    use super::Picked;
    match kind {
        Picked::Start => format!("Start {id}"),
        Picked::Base => match map.base_of(id).and_then(|b| b.player) {
            Some(p) => format!("Base P{p}"),
            None => "Expansion".into(),
        },
        Picked::Entity => map
            .entities
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| content.definition(e.definition.as_str()))
            .map_or_else(|| id.to_string(), |d| d.name.clone()),
        Picked::Object | Picked::Camera => id.to_string(),
    }
}

/// Whether Measure is the tool: Layout's Select with walks.
pub fn measuring(state: &super::State) -> bool {
    state.mode == super::toolbar::Mode::Layout
        && state.category == super::toolbar::Category::Measure
        && state.tool == super::BlockTool::Select
}

/// Measure (Layout's Select with walks): for what is selected, the walk between each two
/// of them, or from the one alone to every start, each labelled with its length and its
/// time at a hero's speed; found again only when the selection or the map changes.
fn measure(
    painter: &egui::Painter,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    rect: Rect,
) {
    if !measuring(&session.blocks) || session.blocks.selection.items.is_empty() {
        session.blocks.layout.measures = None;
        return;
    }
    let (Some(content), Some(map)) = (content, session.map.as_ref()) else {
        return;
    };
    // What is selected where it stands.
    let places: Vec<(super::Picked, String, [f64; 2])> = session
        .blocks
        .selection
        .items
        .iter()
        .filter_map(|(kind, id)| {
            let (x, z) = super::selection_at(map, *kind, id)?;
            Some((*kind, id.clone(), [x, z]))
        })
        .collect();
    let key = (
        session.loaded_at,
        places
            .iter()
            .map(|(k, id, p)| {
                (
                    *k,
                    id.clone(),
                    [(p[0] * 100.0).round() as i64, (p[1] * 100.0).round() as i64],
                )
            })
            .collect::<Vec<_>>(),
    );
    if session
        .blocks
        .layout
        .measures
        .as_ref()
        .is_none_or(|m| m.key != key)
    {
        let _span = tracing::info_span!("layout_measure").entered();
        let Some(terrain) = super::sim_terrain(session, content) else {
            return;
        };
        let Some(map) = session.map.as_ref() else {
            return;
        };
        let capped = places.len() > MEASURED;
        let named: Vec<(String, [f64; 2], Option<u8>)> = places
            .iter()
            .take(MEASURED)
            .map(|(kind, id, p)| {
                // A start or main base stands for its player's start.
                let player = match kind {
                    super::Picked::Start => id.parse().ok(),
                    super::Picked::Base => map.base_of(id).and_then(|b| b.player),
                    _ => None,
                };
                (place_name(map, content, *kind, id), *p, player)
            })
            .collect();
        let mut walks = Vec::new();
        if let [(name, p, player)] = named.as_slice() {
            let goals: Vec<(u8, f64, f64)> = starts(map)
                .into_iter()
                .filter(|s| Some(s.0) != *player)
                .collect();
            let points: Vec<(f64, f64)> = goals.iter().map(|g| (g.1, g.2)).collect();
            for (goal, found) in goals.iter().zip(shortest(&terrain, (p[0], p[1]), &points)) {
                walks.push(measured(
                    name.clone(),
                    format!("Start {}", goal.0),
                    *p,
                    [goal.1, goal.2],
                    found,
                ));
            }
        } else {
            for (i, (name, p, _)) in named.iter().enumerate() {
                let rest = &named[i + 1..];
                let points: Vec<(f64, f64)> = rest.iter().map(|r| (r.1[0], r.1[1])).collect();
                for (other, found) in rest.iter().zip(shortest(&terrain, (p[0], p[1]), &points)) {
                    walks.push(measured(name.clone(), other.0.clone(), *p, other.1, found));
                }
            }
        }
        session.blocks.layout.measures = Some(Measures {
            key,
            walks,
            speed: hero_speed(content),
            capped,
        });
    }
    let Some(m) = &session.blocks.layout.measures else {
        return;
    };
    let plan = session.blocks.layout.plan;
    let at = |p: [f32; 2]| plan.to_screen(rect, p);
    let mut labels: Vec<Rect> = Vec::new();
    for w in &m.walks {
        let points: Vec<Pos2> = w.path.iter().map(|p| at(*p)).collect();
        if points.len() > 1 {
            painter.add(Shape::line(
                points.clone(),
                Stroke::new(4.0, Color32::from_black_alpha(150)),
            ));
            painter.add(Shape::dashed_line(
                &points,
                Stroke::new(2.0, Color32::from_rgb(120, 200, 255)),
                8.0,
                5.0,
            ));
        }
        let label = walk_label(w.metres, m.speed);
        let galley = painter.layout_no_wrap(label, FontId::proportional(12.0), Color32::WHITE);
        let middle = points
            .get(points.len() / 2)
            .copied()
            .unwrap_or(rect.center());
        let mut back = Rect::from_center_size(middle, galley.size() + vec2(12.0, 6.0));
        // Labels of walks sharing a stretch stand apart.
        while labels.iter().any(|l| l.intersects(back)) {
            back = back.translate(vec2(0.0, back.height() + 2.0));
        }
        labels.push(back);
        painter.rect_filled(back, 4, Color32::from_black_alpha(200));
        painter.galley(back.min + vec2(6.0, 3.0), galley, Color32::WHITE);
    }
    if m.capped {
        painter.text(
            rect.left_bottom() + vec2(80.0, -34.0),
            Align2::LEFT_BOTTOM,
            format!("Measuring the first {MEASURED} selected"),
            FontId::proportional(12.0),
            Color32::from_rgb(120, 200, 255),
        );
    }
}

/// One of Measure's walks from `a` to `b`: the path found, or the straight line.
fn measured(
    from: String,
    to: String,
    a: [f64; 2],
    b: [f64; 2],
    found: Option<(f32, Vec<[f32; 2]>)>,
) -> Measured {
    match found {
        Some((metres, path)) => Measured {
            from,
            to,
            path,
            metres: Some(metres),
        },
        None => Measured {
            from,
            to,
            path: vec![[a[0] as f32, a[1] as f32], [b[0] as f32, b[1] as f32]],
            metres: None,
        },
    }
}

/// Layout's part of the view's bar: the readouts, the mirror and Fit.
pub fn bar(ui: &mut egui::Ui, session: &mut Session) {
    use super::strip::toggle;
    use crate::icons::Icon;
    let state = &mut session.blocks.layout;
    if toggle(ui, Icon::Pathing, "Narrow gaps", state.gaps)
        .on_hover_text("Passages narrower than the widest unit, red")
        .clicked()
    {
        state.gaps = !state.gaps;
    }
    if super::strip::keep_detail(ui, session) {
        // The sheet fits its new pane.
        session.blocks.layout.fit = true;
    }
    let symmetry = session.blocks.symmetry;
    let name = match symmetry {
        Symmetry::None => "Mirror off",
        Symmetry::Point => "Mirror: point",
        Symmetry::MirrorX => "Mirror: left–right",
        Symmetry::MirrorZ => "Mirror: top–bottom",
    };
    if toggle(ui, Icon::Symmetry, name, symmetry != Symmetry::None)
        .on_hover_text("Edits repeated in a mirror of the map   Y")
        .clicked()
    {
        let all = Symmetry::ALL;
        let i = all.iter().position(|s| *s == symmetry).unwrap_or(0);
        session.blocks.symmetry = all[(i + 1) % all.len()];
    }
    if toggle(ui, Icon::Minimap, "Fit", false)
        .on_hover_text("The whole map   0")
        .clicked()
    {
        session.blocks.layout.fit = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The projection draws a point where `to_screen` does, and picking finds it again.
    #[test]
    fn the_projection_matches_the_plan() {
        let plan = Plan {
            centre: [100.0, 60.0],
            scale: 3.5,
        };
        let rect = Rect::from_min_size(pos2(40.0, 20.0), vec2(900.0, 600.0));
        let (_, vp) = plan.matrices(rect);
        for p in [[100.0, 60.0], [20.0, 140.0], [170.0, 5.0]] {
            let q = crate::map::view::project(vp, rect, Vec3::new(p[0], 7.0, p[1])).unwrap();
            let r = plan.to_screen(rect, p);
            assert!(q.distance(r) < 0.05, "{q:?} {r:?}");
            let back = plan.to_world(rect, r);
            assert!((back[0] - p[0]).abs() < 1e-3 && (back[1] - p[1]).abs() < 1e-3);
        }
    }

    /// A plateau's edge is a cliff with its hachures falling outwards; a cut corner's
    /// diagonal too.
    #[test]
    fn a_plateau_is_ringed_by_cliffs_falling_outwards() {
        use canopy_content::map::blocks::Cut;
        let size = 64;
        let mut blocks = Blocks::flat(size);
        let halo = MAP_HALO as i32;
        for z in 20..30 {
            for x in 20..30 {
                blocks.set(x + halo, z + halo, Block::ground(3));
            }
        }
        let corner = Block {
            cut: Cut::NorthWest,
            ..Block::ground(3)
        };
        blocks.set(20 + halo, 20 + halo, corner);
        let terrain = blocks.terrain(size);
        let levels = terrain.heights().unwrap();
        let found = cliffs(&blocks, &levels);
        // Four sides of ten metres, less the cut corner's two, and its diagonal.
        assert_eq!(found.len(), 4 * 10 - 2 + 1);
        for c in &found {
            let mid = [(c.a[0] + c.b[0]) / 2.0, (c.a[1] + c.b[1]) / 2.0];
            let out = [mid[0] - 25.0, mid[1] - 25.0];
            assert!(
                c.down[0] * out[0] + c.down[1] * out[1] > 0.0,
                "{c:?} falls inwards"
            );
        }
    }

    /// Drawing again only the pixels over what changed makes the same picture as drawing
    /// it whole.
    #[test]
    fn drawing_what_changed_matches_the_whole_picture() {
        let size = 64;
        let area = Playable {
            x: 4,
            z: 4,
            width: size - 8,
            height: size - 8,
        };
        let source_of = |blocks: &Blocks| {
            let terrain = blocks.terrain(size);
            let levels = terrain.heights().unwrap();
            let water = terrain.water_heights().unwrap();
            Source {
                shape: vec![0.0; levels.len()],
                blocks: blocks.clone(),
                levels,
                water,
            }
        };
        let mut blocks = Blocks::flat(size);
        let was = source_of(&blocks);
        let side = blocks.side as usize;
        let per = per_cell(side);
        let n = side * per;
        let whole = |s: &Source| {
            let mut image = ColorImage::new([n, n], vec![Color32::BLACK; n * n]);
            paint(s, size, area, per, &mut image, (0, 0, n, n));
            image
        };
        let mut image = whole(&was);
        let halo = MAP_HALO as i32;
        for z in 30..36 {
            for x in 10..18 {
                blocks.set(x + halo, z + halo, Block::ground(2));
            }
        }
        blocks.set(
            12 + halo,
            40 + halo,
            Block {
                kind: BlockKind::Deep,
                ..Block::ground(1)
            },
        );
        let now = source_of(&blocks);
        let (x0, z0, x1, z1) = changed_cells(&now, &was).unwrap();
        paint(
            &now,
            size,
            area,
            per,
            &mut image,
            (x0 * per, z0 * per, x1 * per, z1 * per),
        );
        assert!(image == whole(&now));
    }
}
