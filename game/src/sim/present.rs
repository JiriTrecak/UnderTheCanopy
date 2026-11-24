//! One tick's presentation for the seat: stepping the world through its driver, the
//! seat's view, a mission scene's staged view and its camera shot resolved against the
//! whole state.

use super::{Driver, Seat, TickCost};
use canopy_net::Session;
use canopy_scene::live::{Presentation, Presenter};
use canopy_sim::{World, view::View};
use std::{sync::Arc, time::Instant};

/// Whether a unit is held inside another entity or waiting to be placed back (the
/// presenter asks for every entity; a view carries it for owned ones only).
pub fn held(world: &World, id: canopy_sim::entity::EntityId) -> bool {
    world
        .state()
        .entities
        .get(id)
        .and_then(|e| e.unit.as_ref())
        .is_some_and(|u| u.contained.is_some() || u.release.is_some())
}

/// A presented tick before it is published.
pub struct Advanced {
    pub presentation: Presentation,
    pub view: Arc<View>,
    pub held: Arc<Vec<u32>>,
    pub scene: Option<SceneTargets>,
    pub cost: TickCost,
    pub decided: bool,
}

/// A mission's camera shot, resolved for the picture.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SceneTargets {
    /// The saved-camera shot (`Camera.Show`), resolved against the map's cameras.
    pub frames: Option<crate::play::shots::Frames>,
}

/// The shot of `view`'s mission resolved against the map's cameras and, for a preset, the
/// entities its placements made (from the whole state, as the unit shots' targets).
fn frames(world: &World, view: &View) -> Option<crate::play::shots::Frames> {
    let shot = view.mission.as_ref()?.cinema.shot.as_ref()?;
    let cameras = world.mission()?.script.mission.cameras.as_deref();
    let find = |key: &str| {
        named(world, key).map(|e| {
            (
                e.id.0,
                [e.position.x as f32 / 1000.0, e.position.y as f32 / 1000.0],
            )
        })
    };
    crate::play::shots::Frames::resolve(shot, cameras.unwrap_or_default(), &find)
}

/// The shot of `view`'s mission, when it has one.
pub fn scene_targets(world: &World, view: &View) -> Option<SceneTargets> {
    frames(world, view).map(|frames| SceneTargets {
        frames: Some(frames),
    })
}

/// The entity a script's handle key names: its placement, or `#<n>` for a unit the engine
/// made (trained, summoned, created by the script).
pub(super) fn named<'a>(world: &'a World, key: &str) -> Option<&'a canopy_sim::entity::Entity> {
    let id = canopy_sim::mission::entity_named(world.state(), key)?;
    world.state().entities.get(id)
}

/// How far around a mission scene the picture reveals (old `PresentationView`: past a
/// hero's sight, so framing a speaker shows something new), cells.
pub const SCENE_REVEAL_RADIUS: f64 = 36.0;

/// The view a mission scene is shown with (old `PresentationView`): within
/// [`SCENE_REVEAL_RADIUS`] of the scene every cell is in sight and every entity shown,
/// without exploring anything or telling the player's knowledge (the HUD, commands and
/// the AI keep the plain view). `None` when no scene plays, the match is decided or the
/// viewer has no fog.
pub fn stage(world: &World, view: &View) -> Option<View> {
    let mission = view.mission.as_ref()?;
    if !mission.cinema.on || view.outcome.is_some() {
        return None;
    }
    // What the cinematic's camera looks at (all of a wide shot's region or out to a
    // two-actor preset's second actor).
    let frames = frames(world, view)?;
    let [x, z] = frames.to.target().or_else(|| frames.from.target())?;
    let reach = match frames.to {
        crate::play::shots::Framing::Preset(p) => p.reach,
        _ => 0.0,
    };
    let position = canopy_sim::entity::Milli {
        x: (x * 1000.0).round() as i32,
        y: (z * 1000.0).round() as i32,
    };
    let r = SCENE_REVEAL_RADIUS.max(f64::from(reach));
    let fog = view.fog.as_ref()?;
    let (sx, sy) = (
        f64::from(position.x) / 1000.0,
        f64::from(position.y) / 1000.0,
    );
    let size = i64::from(fog.size);
    let near = |x: i64, y: i64| ((x as f64 - sx).hypot(y as f64 - sy)) <= r;
    let mut cells = (*fog.cells).clone();
    let (y0, y1) = (
        ((sy - r).floor() as i64).max(0),
        ((sy + r) as i64).min(size - 1),
    );
    let (x0, x1) = (
        ((sx - r).floor() as i64).max(0),
        ((sx + r) as i64).min(size - 1),
    );
    for y in y0..=y1 {
        for x in x0..=x1 {
            if near(x, y) {
                cells[(y * size + x) as usize] = canopy_sim::vision::VISIBLE;
            }
        }
    }
    let ground = (size * size) as usize;
    for (i, &cell) in fog.deck_cells.iter().enumerate() {
        let cell = i64::from(cell);
        if near(cell % size, cell / size)
            && let Some(node) = cells.get_mut(ground + i)
        {
            *node = canopy_sim::vision::VISIBLE;
        }
    }
    // A revision of its own, above any the simulation reaches, for every staged state:
    // the renderer reloads the staged fog, and the plain one again afterwards.
    let key = u64::from(fog.revision)
        ^ (i64::from(position.x) as u64).rotate_left(21)
        ^ (i64::from(position.y) as u64).rotate_left(42);
    let revision = 0x8000_0000 | (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 33) as u32;
    let mut staged = view.clone();
    staged.fog = Some(fog.restaged(cells, revision));
    // Every entity on the set, live (old: the full view's entities replace known ones).
    let all = world.observer_view();
    let mut entities: std::collections::BTreeMap<_, _> =
        staged.entities.drain(..).map(|e| (e.id(), e)).collect();
    for e in all.entities {
        let (x, y) = (
            f64::from(e.public.position.x) / 1000.0,
            f64::from(e.public.position.y) / 1000.0,
        );
        if (x - sx).hypot(y - sy) <= r {
            entities.insert(e.id(), e);
        }
    }
    staged.entities = entities.into_values().collect();
    Some(staged)
}

/// The view's own units that are held inside another entity or waiting to be placed
/// back, sorted.
pub fn held_units(view: &View) -> Vec<u32> {
    view.entities
        .iter()
        .filter(|e| e.motion.is_some())
        .filter(|e| {
            e.private
                .as_ref()
                .is_some_and(|p| p.contained || p.releasing)
        })
        .map(|e| e.id().0)
        .collect()
}

/// Steps `world` once through `session` and presents the tick for `seat`; `None` while
/// the session waits for the next beat. `shown` presents another seat's view instead
/// (the debug overlay's reveal and fog perspective, single player only); the HUD keeps
/// the seat's own view.
#[cfg(feature = "dev-tools")]
pub fn advance(
    world: &mut World,
    session: &mut Session,
    presenter: &mut Presenter,
    seat: Seat,
    shown: Option<Seat>,
) -> Option<Advanced> {
    advance_with(world, session, &mut Driver::live(), presenter, seat, shown)
}

/// [`advance`] fed by `driver`: the session (recorded when it has a recorder) or a
/// replay; `None` while waiting, or at a replay's end.
pub fn advance_with(
    world: &mut World,
    session: &mut Session,
    driver: &mut Driver,
    presenter: &mut Presenter,
    seat: Seat,
    shown: Option<Seat>,
) -> Option<Advanced> {
    let started = Instant::now();
    match driver {
        Driver::Live { recorder, .. } => {
            let turn = session.advance(world)?;
            if let Some(recorder) = recorder {
                recorder.stepped(&turn.commands, world);
            }
        }
        Driver::Replay(playback) => playback.advance(world)?,
    }
    let stepped = Instant::now();
    Some(present_step(
        world, presenter, seat, shown, started, stepped,
    ))
}

/// Presents the world as it stands for `seat` (or the `shown` seat's picture) after a
/// step that began at `started` and ended at `stepped`.
pub(super) fn present_step(
    world: &World,
    presenter: &mut Presenter,
    seat: Seat,
    shown: Option<Seat>,
    started: Instant,
    stepped: Instant,
) -> Advanced {
    let view = {
        let _span = tracing::trace_span!("seat_view").entered();
        seat.view(world)
    };
    // Another seat's view (debug, replay vision), else a mission scene's staging.
    let other = match shown.filter(|&s| s != seat) {
        Some(s) => Some(s.view(world)),
        None => stage(world, &view),
    };
    let viewed = Instant::now();
    let presentation = presenter.update(world, other.as_ref().unwrap_or(&view), &|id| {
        held(world, id)
    });
    let presented = Instant::now();
    // The next presentation is of a later tick (or follows a reset): the falling bodies
    // take their next step meanwhile, while the world takes its.
    presenter.step_ahead();
    let ms = |a: Instant, b: Instant| (b - a).as_secs_f32() * 1000.0;
    Advanced {
        held: Arc::new(held_units(&view)),
        scene: scene_targets(world, &view),
        presentation,
        decided: view.outcome.is_some(),
        view: Arc::new(view),
        cost: TickCost {
            step: ms(started, stepped),
            view: ms(stepped, viewed),
            present: ms(viewed, presented),
        },
    }
}

/// The presentation of the world as it stands for `seat` (before its first step, or a
/// shot), with the view it was made from.
pub fn present(world: &World, presenter: &mut Presenter, seat: Seat) -> (Presentation, Arc<View>) {
    let view = seat.view(world);
    let staged = stage(world, &view);
    let presentation = presenter.update(world, staged.as_ref().unwrap_or(&view), &|id| {
        held(world, id)
    });
    (presentation, Arc::new(view))
}
