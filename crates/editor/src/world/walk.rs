//! The walk view (D177): the map seen through a unit's third-person camera, to check it
//! as the camera an artist builds assets for shows it, besides the RTS view.
//!
//! A stand-in unit (any unit that moves, heroes too) walks freely over the generated
//! world: no pathing, anywhere on the map's terrain, at its own movement speed (D173),
//! its feet on the ground a unit stands on in a match (the simulation's ground with the
//! sculpted surface, D122; in water, the bed). The camera is the game's own
//! (`canopy_scene::follow`): the stand-in's eye height and boom, the look-up, 55°, the
//! boom kept in front of the ground, scenery and buildings, and the 350 ms blend from the
//! RTS view.

use super::View;
use crate::map::Session;
use canopy_content::{
    Content,
    game::{Definition, Kind},
};
use canopy_render::CameraView;
use canopy_scene::{
    animation::{Animator, FADE, states, stride_rate},
    follow::{self, CameraMode, Follow, Key, Subject},
    models::ModelInfo,
    obstruction::Obstacles,
};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::sync::Arc;

/// The key that walks and stops walking, with Shift (every letter is a tool's or a view's;
/// J is the game's camera key).
pub const KEY: egui::Key = egui::Key::J;
/// How many times faster Shift walks.
pub const FASTER: f32 = 3.0;
/// Radians the view turns per point the pointer is dragged.
const TURN_PER_POINT: f32 = 0.006;
/// Radians a second the arrow keys turn.
const TURN_RATE: f32 = 2.2;
/// A flyer's height when its definition sets none (the simulation's default).
const FLIGHT_HEIGHT: f32 = 6.0;

/// The stand-in as it is drawn and moves.
#[derive(Debug, Clone)]
pub struct StandIn {
    pub id: String,
    file: String,
    /// The model's scale as the game draws it (the look's × the definition's).
    scale: f32,
    /// Cells a second.
    speed: f32,
    /// Above the ground (flyers).
    flight: f32,
    anchor: Option<canopy_content::game::CameraAnchor>,
    health_height: Option<f64>,
    model_scale: f32,
}

impl StandIn {
    pub fn of(content: &Content, id: &str) -> Option<Self> {
        let d = content.definition(id).filter(|d| walks(content, d))?;
        let look = content.look(id)?;
        let movement = d.behaviors.movement.as_ref()?;
        let flyer = movement.locomotion == Some(canopy_content::conditions::Locomotion::Air);
        let model_scale = d.model_scale.unwrap_or(1.0);
        Some(Self {
            id: id.to_string(),
            file: look.file.clone()?,
            scale: (look.scale.unwrap_or(1.0) * model_scale) as f32,
            speed: movement.speed as f32,
            flight: if flyer {
                movement.flight_height.map_or(FLIGHT_HEIGHT, |h| h as f32)
            } else {
                0.0
            },
            anchor: look.camera_anchor.clone(),
            health_height: look.health_height,
            model_scale: model_scale as f32,
        })
    }

    /// Where the camera follows it from, standing at `feet` facing `yaw`, as a match's
    /// unit camera takes it ([`Subject::of`]).
    fn subject(&self, feet: Vec3, yaw: f32) -> Subject {
        Subject::of(
            self.transform(feet, yaw),
            self.anchor.as_ref(),
            self.health_height,
            self.model_scale,
        )
    }

    fn transform(&self, feet: Vec3, yaw: f32) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::splat(self.scale),
            Quat::from_rotation_y(yaw),
            feet,
        )
    }
}

/// Whether `d` can stand in: a unit that moves and has a model.
fn walks(content: &Content, d: &Definition) -> bool {
    d.kind == Kind::Unit
        && d.behaviors.movement.is_some()
        && content
            .look(d.id.as_str())
            .is_some_and(|l| l.file.is_some())
}

/// Every unit that can stand in: each race's roster in its order, then the rest.
pub fn units(content: &Content) -> Vec<&Definition> {
    let mut out: Vec<&Definition> = Vec::new();
    let rosters = content.rules.races.values().flat_map(|r| &r.roster);
    for d in rosters
        .filter_map(|id| content.definition(id.as_str()))
        .chain(&content.definitions)
    {
        if walks(content, d) && !out.iter().any(|o| o.id == d.id) {
            out.push(d);
        }
    }
    out
}

/// The stand-in by default: the first race's first unit that is neither a hero nor a
/// worker, else the first unit that can stand in.
pub fn default_unit(content: &Content) -> Option<String> {
    let first = content.rules.races.values().next().and_then(|race| {
        race.roster
            .iter()
            .filter_map(|id| content.definition(id.as_str()))
            .find(|d| walks(content, d) && d.hero != Some(true) && d.behaviors.work.is_none())
    });
    first
        .or_else(|| units(content).into_iter().next())
        .map(|d| d.id.to_string())
}

/// What the walk shows this frame, for captures and checks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    /// The stand-in's feet.
    pub feet: Vec3,
    /// The ground under them.
    pub ground: f32,
    /// The point the camera follows: the stand-in's eye.
    pub focus: Vec3,
    /// How high the stand-in's eye is above its feet.
    pub eye_height: f32,
    /// Where the camera stands.
    pub eye: Vec3,
    /// Cells a second it walks at.
    pub speed: f32,
}

/// A walk under way.
#[derive(Clone)]
pub struct Walk {
    /// Where the stand-in stands (x, z) and which way it faces: forward is
    /// `(sin yaw, 0, cos yaw)`.
    pub at: [f32; 2],
    pub yaw: f32,
    pub stand_in: StandIn,
    /// The RTS camera and the view to return to.
    before: crate::map::Camera,
    before_view: View,
    follow: Follow,
    /// The blend from the RTS view has begun.
    started: bool,
    animation: Option<(Arc<ModelInfo>, Animator)>,
    /// What stops the boom, for the world and the models it was made of (its id and the
    /// session's scene version).
    obstacles: Option<((u64, u64), Arc<Obstacles>)>,
    /// The camera this frame, which the stage draws through.
    pub view: Option<CameraView>,
    pub probe: Option<Probe>,
}

impl std::fmt::Debug for Walk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Walk")
            .field("at", &self.at)
            .field("yaw", &self.yaw)
            .field("stand_in", &self.stand_in.id)
            .finish_non_exhaustive()
    }
}

/// The view a walk returns to: the one before it, unless that was the Tech view.
fn returning(view: View) -> View {
    match view {
        View::Tech => View::Generated,
        other => other,
    }
}

/// Starts walking: the stand-in on the ground under the centre of the RTS view, facing
/// the way it looks, in the Generated world.
pub fn enter(session: &mut Session, content: &Content) {
    if session.blocks.walk.is_some() || session.map.is_none() {
        return;
    }
    let Some(stand_in) = session
        .blocks
        .walker
        .as_deref()
        .and_then(|id| StandIn::of(content, id))
        .or_else(|| default_unit(content).and_then(|id| StandIn::of(content, &id)))
    else {
        session.error = Some("No unit can stand in for the walk.".into());
        return;
    };
    // Looking through a saved camera ends: the editor's own camera is the one to return to.
    if let Some((_, before)) = session.blocks.looking.take() {
        session.camera = before;
    }
    session.blocks.walker = Some(stand_in.id.clone());
    let camera = session.camera;
    let before_view = session.blocks.view;
    if session.blocks.set_view(View::Generated) {
        session.stale = true;
    }
    session.blocks.drag = None;
    session.blocks.walk = Some(Walk {
        at: camera.focus,
        // The RTS camera looks along −(sin yaw, cos yaw).
        yaw: camera.yaw + std::f32::consts::PI,
        stand_in,
        before: camera,
        before_view,
        follow: Follow::default(),
        started: false,
        animation: None,
        obstacles: None,
        view: None,
        probe: None,
    });
}

/// Stops walking: the RTS camera as it was, centred on where the stand-in stands, over
/// the view shown before.
pub fn leave(session: &mut Session) {
    let Some(walk) = session.blocks.walk.take() else {
        return;
    };
    session.camera = walk.before;
    session.camera.focus = walk.at;
    if session.blocks.set_view(returning(walk.before_view)) {
        session.stale = true;
    }
}

/// Changes the stand-in (the view blends to its camera).
pub fn stand_in(session: &mut Session, content: &Content, id: &str) {
    let Some(next) = StandIn::of(content, id) else {
        return;
    };
    session.blocks.walker = Some(id.to_string());
    if let Some(walk) = &mut session.blocks.walk {
        walk.stand_in = next;
        walk.animation = None;
    }
}

/// Moves the stand-in by this frame's keys and drags, and places the camera after it.
pub fn frame(
    ui: &egui::Ui,
    session: &mut Session,
    content: &Content,
    response: &egui::Response,
    input: &egui::InputState,
    rect: egui::Rect,
) {
    let _span = tracing::info_span!("map_walk").entered();
    let (Some(map), Some(scene)) = (session.map.as_ref(), session.scene.clone()) else {
        return;
    };
    let pack = session.blocks.palette.pack().cloned();
    let version = session.version;
    let Some(walk) = session.blocks.walk.as_mut() else {
        return;
    };
    let dt = input.stable_dt.clamp(0.0, 0.1);
    let typing = ui.ctx().egui_wants_keyboard_input();
    let held = |keys: &[egui::Key]| !typing && keys.iter().any(|k| input.key_down(*k));
    // Turning: a drag with any button, or the side arrows.
    if response.dragged() {
        walk.yaw -= response.drag_delta().x * TURN_PER_POINT;
    }
    let turn = f32::from(u8::from(held(&[egui::Key::ArrowLeft])))
        - f32::from(u8::from(held(&[egui::Key::ArrowRight])));
    walk.yaw = (walk.yaw + turn * TURN_RATE * dt).rem_euclid(std::f32::consts::TAU);
    let ahead = f32::from(u8::from(held(&[egui::Key::W, egui::Key::ArrowUp])))
        - f32::from(u8::from(held(&[egui::Key::S, egui::Key::ArrowDown])));
    let side =
        f32::from(u8::from(held(&[egui::Key::D]))) - f32::from(u8::from(held(&[egui::Key::A])));
    let (sin, cos) = walk.yaw.sin_cos();
    // Forward (sin, cos); the camera's right, seen from behind, is (−cos, sin).
    let direction = (Vec2::new(sin, cos) * ahead + Vec2::new(-cos, sin) * side).normalize_or_zero();
    let moving = direction != Vec2::ZERO;
    let pace = walk.stand_in.speed * if input.modifiers.shift { FASTER } else { 1.0 };
    if moving {
        let edge = canopy_content::map::MAP_HALO as f32;
        let size = map.size as f32;
        walk.at[0] = (walk.at[0] + direction.x * pace * dt).clamp(-edge, size + edge);
        walk.at[1] = (walk.at[1] + direction.y * pace * dt).clamp(-edge, size + edge);
    }
    // The ground a unit stands on in a match: the simulation's (the bed in water) with the
    // sculpted surface (D122).
    let built = &scene.built;
    let ground = |x: f32, z: f32| built.ground(map, f64::from(x), f64::from(z)) as f32;
    let [x, z] = walk.at;
    let under = ground(x, z);
    let feet = Vec3::new(x, under + walk.stand_in.flight, z);
    let subject = walk.stand_in.subject(feet, walk.yaw);
    // What stops the boom: the scenery and the buildings standing in the world, as in a
    // match (units never do).
    let key = (built.id, version);
    if walk.obstacles.as_ref().is_none_or(|(k, _)| *k != key)
        && let Some(pack) = &pack
    {
        let _span = tracing::info_span!("map_walk_obstacles").entered();
        let obstacles = Obstacles::new(pack, &built.world.statics, &scene.models);
        walk.obstacles = Some((key, Arc::new(obstacles)));
    }
    let solid: Vec<&canopy_render::actors::ActorInstance> = scene
        .actors
        .iter()
        .zip(&scene.keys)
        .filter(|(_, (picked, id))| solid(map, content, *picked, id))
        .map(|(a, _)| a)
        .collect();
    let obstacles = walk.obstacles.as_ref().map(|(_, o)| o.clone());
    let obstruction = |origin: Vec3, dir: Vec3, far: f32| {
        let Some(o) = &obstacles else {
            return far;
        };
        let mut nearest = o.scenery(origin, dir, far, &|_| false);
        for a in &solid {
            nearest = o.live(a.model, &a.transform, origin, dir, nearest);
        }
        nearest
    };
    // The boom stops in front of the ground as the terrain draws it.
    let fallback = Surface(&ground);
    let terrain: &dyn canopy_render::camera::Ground = match &built.world.terrain {
        Some(t) => t,
        None => &fallback,
    };
    let aspect = rect.width() / rect.height().max(1.0);
    let Some(pose) = follow::ground_pose(&subject, CameraMode::ThirdPerson, terrain, &obstruction)
    else {
        return;
    };
    // The blend starts from the RTS view shown before.
    if !walk.started {
        let camera = walk.before;
        let (eye, target) = camera.eye_target(ground(camera.focus[0], camera.focus[1]));
        let distance = camera.distance.max(1.0);
        walk.follow.shown(&CameraView::look_at(
            eye,
            target,
            camera.fov_y(aspect),
            aspect,
            distance * 0.02,
            distance * 6.0,
        ));
        walk.started = true;
    }
    let unit = units(content)
        .iter()
        .position(|d| d.id.as_str() == walk.stand_in.id)
        .unwrap_or(0) as u32;
    let view = walk
        .follow
        .view(Key::unit(CameraMode::ThirdPerson, unit), &pose, dt, aspect);
    walk.view = Some(view);
    walk.probe = Some(Probe {
        feet,
        ground: under,
        focus: pose.focus,
        eye_height: subject.eye_height,
        eye: view.eye,
        speed: pace,
    });
    // The stand-in, running while it moves and idle while it stands, in player 1's colour.
    let poses = pack.as_ref().and_then(|pack| {
        if walk.animation.is_none() {
            let info = canopy_scene::models::read_kept(pack, &walk.stand_in.file);
            walk.animation = Animator::new(&info).map(|a| (info, a));
        }
        let (info, animator) = walk.animation.as_mut()?;
        let state = if !moving {
            states::IDLE
        } else if info.has(states::RUN) {
            states::RUN
        } else {
            states::WALK
        };
        animator.set_state(info, state, false, FADE);
        // The gait follows the ground speed in the model's own metres (as in a match).
        let model_speed = pace / walk.stand_in.scale.max(1e-3);
        animator.set_rate(stride_rate(info, state, Some(model_speed)));
        animator.update(info, dt);
        Some(animator.poses(info))
    });
    session.overlay.walker = Some(crate::stage::Walker {
        model: walk.stand_in.file.clone(),
        transform: walk.stand_in.transform(feet, walk.yaw),
        owner: scene.colors.first().copied(),
        poses: poses.unwrap_or_default(),
    });
    ui.ctx().request_repaint();
}

/// Whether what a scene actor stands for stops the camera's boom: buildings, starts'
/// halls and bases, never units or items.
fn solid(
    map: &canopy_content::map::UtcMap,
    content: &Content,
    picked: crate::map::tools::Picked,
    id: &str,
) -> bool {
    use crate::map::tools::Picked;
    match picked {
        Picked::Start | Picked::Base => true,
        Picked::Entity => map
            .entities
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| content.definition(e.definition.as_str()))
            .is_some_and(|d| matches!(d.kind, Kind::Building | Kind::Resource)),
        Picked::Object | Picked::Camera => false,
    }
}

/// A ground of a height function, dry.
struct Surface<'a>(&'a dyn Fn(f32, f32) -> f32);

impl canopy_render::camera::Ground for Surface<'_> {
    fn height(&self, x: f32, z: f32) -> f32 {
        (self.0)(x, z)
    }
    fn water(&self, _: f32, _: f32) -> Option<f32> {
        None
    }
}

/// The walk's panel at the view's top left: the stand-in and the keys.
pub fn panel(ctx: &egui::Context, session: &mut Session, content: &Content, view: egui::Rect) {
    use crate::theme::*;
    let Some(current) = session.blocks.walk.as_ref().map(|w| w.stand_in.id.clone()) else {
        return;
    };
    let items: Vec<(String, String, Option<String>)> = units(content)
        .into_iter()
        .map(|d| {
            let name = if d.name.is_empty() {
                d.id.to_string()
            } else {
                d.name.clone()
            };
            (d.id.to_string(), name, Some(d.id.to_string()))
        })
        .collect();
    let icon = |id: &str| {
        content
            .definition(id)
            .map(|d| format!("{}/image.png", d.icon.as_str()))
    };
    let mut chosen = None;
    egui::Area::new(egui::Id::new(("walk-panel", &session.root)))
        .order(egui::Order::Foreground)
        .fixed_pos(view.left_top() + egui::vec2(12.0, 12.0))
        .constrain_to(view)
        .show(ctx, |ui| {
            super::strip_frame()
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(250.0);
                    let palette = &mut session.blocks.palette;
                    chosen = super::gallery::picture_dropdown(
                        ui,
                        "Stand-in",
                        &current,
                        &items,
                        |ui, r, id| {
                            let picture = icon(id).and_then(|i| palette.icon(ui.ctx(), &i));
                            if !super::gallery::image(ui, r, picture) {
                                super::gallery::sign(ui, r, crate::icons::Icon::Units);
                            }
                        },
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "W A S D walk · drag or ← → turn · Shift faster · Esc or ⇧J leaves",
                        )
                        .size(11.0)
                        .color(MUTED),
                    );
                });
        });
    if let Some(id) = chosen {
        stand_in(session, content, &id);
    }
}

/// The walk's camera and probe of the open map (captures).
pub fn probe(session: &Session) -> Option<Probe> {
    session.blocks.walk.as_ref()?.probe
}
