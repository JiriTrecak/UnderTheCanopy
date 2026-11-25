//! What a brush would lay, shown under the pointer before a click, at about half
//! opacity: Ground paint its soil's texture blended in by the brush's falloff (and its
//! flecks); Shape the ground as it would be, tinted warm where it rises and blue where it
//! sinks; Details the very pieces a click lays; Scatter ghosts of the very models a click
//! lays (the same seed, so the click places exactly those), with their mirror's twins.
//!
//! Everything is drawn over the view (egui) or as ghost models of the stage; nothing makes
//! the world again. Each preview is worked out again only when the pointer, the brush or
//! the map changes.

use super::detail;
use super::palette::Choice;
use super::scatter;
use super::sculpt;
use super::{BlockTool, Symmetry, View};
use crate::map::Session;
use canopy_content::map::Detail;
use canopy_content::map::blocks::Blocks;
use egui::{Color32, Pos2};
use glam::{Mat4, Quat, Vec2, Vec3};

/// How much of what a brush lays its preview shows.
pub const OPACITY: f32 = 0.5;

/// The previews last worked out, by what they were worked out from.
#[derive(Default)]
pub struct Cache {
    sculpt: Option<(String, Vec<sculpt::Moved>)>,
    detail: Option<(String, Vec<Detail>)>,
    scatter: Option<(String, Vec<scatter::Laid>)>,
    /// The ground scatter lays on, by the map's store generation.
    ground: Option<(Option<u64>, scatter::Ground)>,
    /// Scenery ids and their pack models.
    models: Option<Vec<(String, String)>>,
    /// What the last frame showed: the brush's preview and how many pieces (corners for
    /// Shape, 1 for Ground's paint), for captures.
    pub shown: Option<(&'static str, usize)>,
}

impl Cache {
    /// Where the pieces a Scatter click would lay stand (their objects' x, z), for
    /// captures: the click lays exactly these.
    pub fn scatter_pieces(&self) -> Vec<[f32; 2]> {
        match (&self.shown, &self.scatter) {
            (Some(("scatter", _)), Some((_, laid))) => laid.iter().map(|l| [l.x, l.z]).collect(),
            _ => Vec::new(),
        }
    }
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cache").finish_non_exhaustive()
    }
}

impl Clone for Cache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// A ghost model the stage draws: its pack model and where it stands.
pub type Ghost = (String, Mat4);

/// Draws the hovered brush's preview at world `p` (the point a click would start its
/// stroke at; none while the pointer is elsewhere or a stroke is under way) through
/// `to_screen`, and returns the ghost models it adds to the stage.
#[allow(clippy::too_many_arguments)]
pub fn hover(
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    blocks: &Blocks,
    painter: &egui::Painter,
    to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
    p: Option<Vec3>,
    shift: bool,
) -> Vec<Ghost> {
    let _span = tracing::info_span!("brush_preview").entered();
    session.blocks.caches.ghosts.shown = None;
    let Some(p) = p else {
        return Vec::new();
    };
    let dressed = matches!(session.blocks.view, View::Generated | View::Split);
    let (shown, ghosts) = match session.blocks.tool {
        BlockTool::Ground if !session.blocks.lasso => (
            ("ground", ground(session, painter, to_screen, p, shift)),
            Vec::new(),
        ),
        BlockTool::Shape => (
            (
                "shape",
                shape(session, blocks, painter, to_screen, p, shift),
            ),
            Vec::new(),
        ),
        BlockTool::Detail if dressed && !shift => (
            ("detail", details(session, painter, to_screen, p)),
            Vec::new(),
        ),
        BlockTool::Scatter if dressed && !shift => match content {
            Some(content) => {
                let (n, ghosts) = scenery(session, content, painter, to_screen, p);
                (("scatter", n), ghosts)
            }
            None => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    session.blocks.caches.ghosts.shown = Some(shown);
    ghosts
}

/// The mirror's twin of world point `p`, when the map is mirrored.
fn twin(session: &Session, p: [f32; 2]) -> Option<[f32; 2]> {
    let symmetry = session.blocks.symmetry;
    let size = session.map.as_ref()?.size;
    (symmetry != Symmetry::None).then(|| symmetry.point(p, size))
}

/// The ground height at world (`x`, `z`) as the view draws it.
fn ground_y(session: &Session, x: f32, z: f32) -> f32 {
    session
        .map
        .as_ref()
        .map_or(0.0, |m| crate::map::tools::ground_at(m, x, z))
}

/// Ground paint: the soil's texture where the brush lays it, faded by its weight there.
fn ground(
    session: &mut Session,
    painter: &egui::Painter,
    to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
    p: Vec3,
    shift: bool,
) -> usize {
    let Some(scene) = session.scene.clone() else {
        return 0;
    };
    let state = &mut session.blocks;
    // Shift paints the base back.
    let index = if shift {
        0
    } else {
        usize::from(state.tools.ground)
    };
    let layers = scene.light.biome.terrain.ordered();
    let Some(layer) = layers.get(index) else {
        return 0;
    };
    let Some(texture) = state
        .caches
        .palette
        .ground_tile(painter.ctx(), &layer.albedo)
    else {
        return 0;
    };
    let (radius, strength, falloff, noise) = (
        state.tools.ground_brush.radius.max(0.25),
        state.tools.ground_brush.strength.clamp(0.0, 1.0),
        state.tools.ground_brush.falloff,
        state.tools.ground_brush.noise,
    );
    let tint = layer.tint.0;
    let [c, s, ox, oy] = layer.frame();
    let scale = layer.tiling * 0.08;
    let uv = |x: f32, z: f32| {
        let (u, v) = (x * scale, z * scale);
        Pos2::new(c * u - s * v + ox, s * u + c * v + oy)
    };
    let mut centres = vec![[p.x, p.z]];
    centres.extend(twin(session, [p.x, p.z]));
    let count = centres.len();
    for centre in centres {
        let centre = Vec2::from_array(centre);
        let weight = |q: Vec2| {
            sculpt::weight(q.distance(centre), radius, falloff)
                * strength
                * sculpt::speckle(q, noise)
        };
        // As fine as the paint's samples (half a metre), at most 96 across.
        let step = (radius * 2.0 / 96.0).max(0.5);
        textured_disc(
            painter,
            texture,
            to_screen,
            &|x, z| ground_y(session, x, z) + 0.06,
            centre,
            radius,
            step,
            &|q| {
                let a = (weight(q) * 0.85 + if weight(q) > 0.0 { 0.15 } else { 0.0 }) * OPACITY;
                Color32::from_rgba_unmultiplied(tint[0], tint[1], tint[2], (a * 255.0) as u8)
            },
            &uv,
        );
    }
    count
}

/// A disc of radius `radius` round `centre` on the ground, a grid `step` metres a cell,
/// textured by `uv` and coloured by `color` at each corner.
#[allow(clippy::too_many_arguments)]
fn textured_disc(
    painter: &egui::Painter,
    texture: egui::TextureId,
    to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
    height: &dyn Fn(f32, f32) -> f32,
    centre: Vec2,
    radius: f32,
    step: f32,
    color: &dyn Fn(Vec2) -> Color32,
    uv: &dyn Fn(f32, f32) -> Pos2,
) {
    let n = ((radius * 2.0) / step).ceil() as i32 + 1;
    let origin = centre - Vec2::splat(radius);
    let mut mesh = egui::Mesh::with_texture(texture);
    let mut index: Vec<Option<u32>> = Vec::with_capacity((n * n) as usize);
    for j in 0..n {
        for i in 0..n {
            let q = origin + Vec2::new(i as f32, j as f32) * step;
            let inside = q.distance(centre) <= radius + step;
            let at = inside
                .then(|| to_screen(Vec3::new(q.x, height(q.x, q.y), q.y)))
                .flatten();
            index.push(at.map(|pos| {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos,
                    uv: uv(q.x, q.y),
                    color: color(q),
                });
                (mesh.vertices.len() - 1) as u32
            }));
        }
    }
    let at = |i: i32, j: i32| index[(j * n + i) as usize];
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            if let (Some(a), Some(b), Some(c), Some(d)) =
                (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1))
            {
                mesh.indices.extend([a, b, d, a, d, c]);
            }
        }
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// Shape: the ground as the stroke would leave it, warm where it rises, blue where it
/// sinks, faint where the brush reaches without moving it.
fn shape(
    session: &mut Session,
    blocks: &Blocks,
    painter: &egui::Painter,
    to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
    p: Vec3,
    shift: bool,
) -> usize {
    let state = &session.blocks;
    let mut brush = state.tools.sculpt.clone();
    if shift && brush.brush == sculpt::Brush::Raise {
        brush.brush = sculpt::Brush::Lower;
    }
    // Roughen's bumps differ stroke by stroke, as the stroke seeds them.
    brush.seed ^= (u64::from(p.x.to_bits()) << 32) | u64::from(p.z.to_bits());
    let radius = state.tools.shape_radius;
    let symmetry = state.symmetry;
    let key = format!(
        "{:?}|{:?}|{radius}|{:?}|{:?}|{:?}",
        [p.x.to_bits(), p.z.to_bits()],
        brush,
        symmetry,
        session.loaded_at,
        session.map.as_ref().map(|m| m.size),
    );
    let moved = match &session.blocks.caches.ghosts.sculpt {
        Some((k, moved)) if *k == key => moved.clone(),
        _ => {
            let path = [[p.x, p.z]];
            let mirrored = twin(session, [p.x, p.z]).map(|q| [q]);
            let mut paths: Vec<&[[f32; 2]]> = vec![&path];
            if let Some(m) = &mirrored {
                paths.push(m);
            }
            let moved = sculpt::preview(blocks, &paths, radius, &brush, symmetry);
            session.blocks.caches.ghosts.sculpt = Some((key, moved.clone()));
            moved
        }
    };
    if moved.is_empty() {
        return 0;
    }
    // Wide brushes draw every other corner (or fewer): the shape reads the same.
    let stride = ((radius / 24.0).ceil() as i32).max(1);
    let (lo, hi) = moved.iter().fold(
        ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN)),
        |(lo, hi), m| {
            (
                (lo.0.min(m.corner.0), lo.1.min(m.corner.1)),
                (hi.0.max(m.corner.0), hi.1.max(m.corner.1)),
            )
        },
    );
    let w = (hi.0 - lo.0 + 1) as usize;
    let h = (hi.1 - lo.1 + 1) as usize;
    let mut grid: Vec<Option<u32>> = vec![None; w * h];
    // The new surface's heights, to light it from the north-west so its shape reads.
    let mut height: Vec<Option<f32>> = vec![None; w * h];
    for m in &moved {
        let (i, j) = m.corner;
        height[(j - lo.1) as usize * w + (i - lo.0) as usize] = Some(m.after);
    }
    let height_at = |i: i32, j: i32| -> Option<f32> {
        if i < lo.0 || j < lo.1 || i > hi.0 || j > hi.1 {
            return None;
        }
        height[(j - lo.1) as usize * w + (i - lo.0) as usize]
    };
    let mut mesh = egui::Mesh::default();
    for m in &moved {
        let (i, j) = m.corner;
        if (i - lo.0) % stride != 0 || (j - lo.1) % stride != 0 {
            continue;
        }
        let Some(pos) = to_screen(Vec3::new(m.at.x, m.after + 0.05, m.at.y)) else {
            continue;
        };
        let delta = m.after - m.before;
        let shown = (delta.abs() / 0.6).min(1.0);
        let (r, g, b) = if delta >= 0.0 {
            (255, 186, 92)
        } else {
            (96, 170, 255)
        };
        let a = OPACITY * m.weight.max(0.2) * (0.3 + 0.7 * shown);
        let slope = |di: i32, dj: i32| {
            let (p, q) = (height_at(i + di, j + dj), height_at(i - di, j - dj));
            match (p, q) {
                (Some(p), Some(q)) => (p - q) / 2.0,
                _ => 0.0,
            }
        };
        // Lit where it faces the north-west, shaded where it turns away.
        let light = (1.0 - (slope(1, 0) + slope(0, 1)) * 1.6).clamp(0.45, 1.35);
        let lit = |c: u8| (f32::from(c) * light).clamp(0.0, 255.0) as u8;
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: egui::epaint::WHITE_UV,
            color: Color32::from_rgba_unmultiplied(lit(r), lit(g), lit(b), (a * 255.0) as u8),
        });
        grid[(j - lo.1) as usize * w + (i - lo.0) as usize] =
            Some((mesh.vertices.len() - 1) as u32);
    }
    let at = |i: i32, j: i32| -> Option<u32> {
        if i > hi.0 || j > hi.1 {
            return None;
        }
        grid[(j - lo.1) as usize * w + (i - lo.0) as usize]
    };
    let mut j = lo.1;
    while j <= hi.1 {
        let mut i = lo.0;
        while i <= hi.0 {
            if let (Some(a), Some(b), Some(c), Some(d)) = (
                at(i, j),
                at(i + stride, j),
                at(i, j + stride),
                at(i + stride, j + stride),
            ) {
                mesh.indices.extend([a, b, d, a, d, c]);
            }
            i += stride;
        }
        j += stride;
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
    moved.len()
}

/// Details: the pieces a click would lay, each its picture on the ground.
fn details(
    session: &mut Session,
    painter: &egui::Painter,
    to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
    p: Vec3,
) -> usize {
    let Some(scene) = detail::sets(session) else {
        return 0;
    };
    let Some(map) = &session.map else {
        return 0;
    };
    let brush = &session.blocks.tools.detail;
    if brush.pick == detail::Pick::Eraser {
        return 0;
    }
    let sets = &scene.light.biome.details;
    let key = format!(
        "{:?}|{}|{:?}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{}",
        [p.x.to_bits(), p.z.to_bits()],
        brush.set,
        brush.pick,
        brush.radius,
        brush.density,
        brush.size,
        brush.vary,
        brush.turn,
        brush.seed,
        session.blocks.symmetry,
        session.loaded_at,
        map.authoring.details.len(),
    );
    let laid = match &session.blocks.caches.ghosts.detail {
        Some((k, laid)) if *k == key => laid.clone(),
        _ => {
            let before = &map.authoring.details;
            let symmetry = session.blocks.symmetry;
            let size = map.size;
            let mirror =
                |q: [f32; 2]| (symmetry != Symmetry::None).then(|| symmetry.point(q, size));
            let after = detail::after(
                brush,
                sets,
                before,
                &[[p.x, p.z]],
                [p.x, p.z],
                false,
                mirror,
            )
            .unwrap_or_default();
            let laid: Vec<Detail> = after.get(before.len()..).unwrap_or_default().to_vec();
            session.blocks.caches.ghosts.detail = Some((key, laid.clone()));
            laid
        }
    };
    let (Some(map), palette) = (&session.map, &mut session.blocks.caches.palette) else {
        return 0;
    };
    for d in &laid {
        let Some(s) = sets.iter().position(|set| set.id == d.set) else {
            continue;
        };
        let Some((i, piece)) = sets[s].piece(&d.piece) else {
            continue;
        };
        let Some(texture) = palette.texture(painter.ctx(), Choice::Piece(s as u8, i as u16)) else {
            continue;
        };
        // As the ground draws it (`canopy_scene::details`): the picture's right and down
        // on the ground, its square as wide as the piece's longer side.
        let [sx, sz] = piece.span.map(|v| v.max(1) as f32);
        let width = d.size as f32;
        let side = width.max(width * sz / sx);
        let (sin, cos) = (d.yaw as f32).sin_cos();
        let (right, down) = (Vec2::new(cos, sin), Vec2::new(-sin, cos));
        let centre = Vec2::new(d.x as f32, d.z as f32);
        let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].map(|(u, v)| {
            let q = centre + right * (u * side) + down * (v * side);
            to_screen(Vec3::new(
                q.x,
                crate::map::tools::ground_at(map, q.x, q.y) + 0.05,
                q.y,
            ))
        });
        let [Some(a), Some(b), Some(c), Some(e)] = corners else {
            continue;
        };
        let mut mesh = egui::Mesh::with_texture(texture);
        let tint = Color32::from_white_alpha((OPACITY * 255.0) as u8);
        for (pos, uv) in [
            (a, (0.0, 0.0)),
            (b, (1.0, 0.0)),
            (c, (1.0, 1.0)),
            (e, (0.0, 1.0)),
        ] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: Pos2::new(uv.0, uv.1),
                color: tint,
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        painter.add(egui::Shape::mesh(mesh));
    }
    laid.len()
}

/// Scatter: the pieces a click would lay, as ghost models (and their footprints faint on
/// the ground, so small ones read too).
fn scenery(
    session: &mut Session,
    content: &canopy_content::Content,
    painter: &egui::Painter,
    to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
    p: Vec3,
) -> (usize, Vec<Ghost>) {
    let Some(map) = &session.map else {
        return (0, Vec::new());
    };
    let brush = &session.blocks.tools.scatter;
    let Some(set) = brush.set(&content.scatter) else {
        return (0, Vec::new());
    };
    let Ok(lay) = scatter::Lay::of(brush, set, content) else {
        return (0, Vec::new());
    };
    let key = format!(
        "{:?}|{}|{:?}|{:?}|{:?}",
        [p.x.to_bits(), p.z.to_bits()],
        set.id,
        lay,
        session.blocks.symmetry,
        session.loaded_at,
    );
    let laid = match &session.blocks.caches.ghosts.scatter {
        Some((k, laid)) if *k == key => laid.clone(),
        _ => {
            let fresh = !matches!(&session.blocks.caches.ghosts.ground, Some((at, _)) if *at == session.loaded_at);
            if fresh {
                match scatter::Ground::of(map, content) {
                    Ok(ground) => {
                        session.blocks.caches.ghosts.ground = Some((session.loaded_at, ground))
                    }
                    Err(_) => return (0, Vec::new()),
                }
            }
            let Some((_, ground)) = &session.blocks.caches.ghosts.ground else {
                return (0, Vec::new());
            };
            let symmetry = session.blocks.symmetry;
            let size = map.size;
            let mirror =
                |q: [f32; 2]| (symmetry != Symmetry::None).then(|| symmetry.point(q, size));
            let laid =
                scatter::stroke(ground, &[], content, &lay, &[[p.x, p.z]], false, mirror).laid;
            session.blocks.caches.ghosts.scatter = Some((key, laid.clone()));
            laid
        }
    };
    let ring = Color32::from_rgba_unmultiplied(140, 220, 120, 110);
    let mut ghosts = Vec::new();
    for piece in &laid {
        let (x, z) = (piece.x + 0.5, piece.z + 0.5);
        let y = ground_y(session, x, z);
        if let Some(model) = model_of(session, &piece.scenery) {
            ghosts.push((
                model,
                Mat4::from_scale_rotation_translation(
                    Vec3::splat(piece.scale),
                    Quat::from_rotation_y(piece.yaw),
                    Vec3::new(x, y, z),
                ),
            ));
        }
        let r = lay
            .pieces
            .iter()
            .find(|q| q.scenery == piece.scenery)
            .map_or(0.5, |q| q.radius)
            * piece.scale;
        let points: Vec<Pos2> = (0..=20)
            .filter_map(|k| {
                let a = k as f32 / 20.0 * std::f32::consts::TAU;
                let q = Vec2::new(x, z) + Vec2::from_angle(a) * r.max(0.3);
                to_screen(Vec3::new(q.x, ground_y(session, q.x, q.y) + 0.08, q.y))
            })
            .collect();
        if points.len() > 2 {
            painter.add(egui::Shape::line(points, egui::Stroke::new(1.0, ring)));
        }
    }
    (laid.len(), ghosts)
}

/// The pack model of scenery `id` (the pack's scenery read once).
fn model_of(session: &mut Session, id: &str) -> Option<String> {
    if session.blocks.caches.ghosts.models.is_none() {
        let all = session
            .blocks
            .caches
            .palette
            .pack()
            .and_then(|pack| pack.scenery().ok())
            .map(|table| {
                table
                    .prototypes
                    .into_iter()
                    .map(|p| (p.id, p.model))
                    .collect()
            })
            .unwrap_or_default();
        session.blocks.caches.ghosts.models = Some(all);
    }
    let models = session.blocks.caches.ghosts.models.as_ref()?;
    models.iter().find(|(k, _)| k == id).map(|(_, m)| m.clone())
}
