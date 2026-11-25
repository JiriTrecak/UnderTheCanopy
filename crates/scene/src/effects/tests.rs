//! Effect timing and evaluation on test-owned effects.

use super::frame::{EffectEvaluator, cue_time};
use super::testing::layer as test_layer;
use super::*;
use canopy_assets::{BillboardMode, CookedEffect, CookedRenderer, CookedSpawner, EffectLayer};
use canopy_render::effects::EffectFrame;
use canopy_sim::{
    abilities::{AbilityId, events::EventPoint},
    entity::EntityId,
};
use serde_json::json;

/// A layer of particles drawing `texture`, starting 0.1 s after its event.
fn drawn(texture: Option<&str>) -> EffectLayer {
    EffectLayer {
        start: 0.1,
        spawners: vec![CookedSpawner::Burst {
            count: 4.0,
            time: 0.0,
            every: 0.0,
        }],
        renderers: vec![CookedRenderer {
            texture: texture.map(str::to_string),
            mode: BillboardMode::Camera,
            additive: true,
            distort: false,
            soft: 0.0,
            flipbook: [1, 1],
            crossfade: false,
            core: 0.0,
            ramp: None,
            softness: 0.1,
            aspect: 1.0,
            taper: 1.0,
        }],
        capacity: 8,
        track: None,
        ..test_layer("layer", false, false)
    }
}

fn effect(id: &str, looping: bool, layers: Vec<EffectLayer>) -> CookedEffect {
    CookedEffect {
        id: id.into(),
        duration: 1.0,
        looping,
        layers,
    }
}

fn presentation(bindings: serde_json::Value) -> Presentation {
    serde_json::from_value(json!({
        "animations": {"prepare": "cast", "release": "cast", "recover": "cast", "fallback": "idle"},
        "effects": bindings,
    }))
    .unwrap()
}

fn director(effects: Vec<CookedEffect>, bindings: serde_json::Value) -> EffectDirector {
    let mut effects = effects;
    effects.sort_by(|a, b| a.id.cmp(&b.id));
    let table = Arc::new(EffectTable { effects });
    let p = presentation(bindings);
    EffectDirector::bind(table, &[Some(&p)], BTreeMap::new(), |_| None)
}

struct Nowhere;

impl EffectScene for Nowhere {
    fn anchor(&self, _: u32) -> Option<Vec3> {
        None
    }
    fn socket(&self, _: u32, _: &str) -> Option<(Vec3, Quat)> {
        None
    }
    fn floor(&self, _: Milli, _: Option<&str>) -> f32 {
        0.0
    }
    fn missile_pose(&self, _: u32) -> Option<(Vec3, Vec3)> {
        None
    }
}

fn event(id: u32, tick: u32, kind: EventKind, cast: u32) -> AbilityEvent {
    let point = EventPoint {
        x: 10_000,
        y: 20_000,
        height: 1.0,
    };
    AbilityEvent {
        id,
        cast,
        tick,
        ability: AbilityId(0),
        kind,
        caster: EntityId(1),
        target: Some(EntityId(2)),
        origin: point,
        source: EntityId(1),
        point,
        viewers: Vec::new(),
        amount: None,
        status: None,
        reason: None,
        duration_ticks: None,
        radius: None,
        until_death: false,
        spawned: Vec::new(),
        centre: None,
    }
}

fn step(d: &mut EffectDirector, tick: u32, events: &[AbilityEvent]) -> EffectSnapshot {
    d.step(
        &Sightings {
            tick,
            events,
            ..Sightings::default()
        },
        &Nowhere,
    )
}

/// Scenery effects (D118) play on screen only, the nearest first within the budget; the
/// same spot at the same time plays the same.
#[test]
fn scenery_effects_play_on_screen_within_their_budget() {
    let mut d = director(
        vec![effect("effect.test.flame", true, vec![drawn(None)])],
        json!([]),
    );
    let spot = |x: f32, z: f32, seed: u32| crate::statics::SceneryEffectSpot {
        effect: "effect.test.flame".into(),
        position: Vec3::new(x, 0.0, z),
        seed,
    };
    d.set_scenery(&[
        spot(0.0, 0.0, 1),
        spot(4.0, 0.0, 2),
        // Far behind the camera.
        spot(0.0, -500.0, 3),
        crate::statics::SceneryEffectSpot {
            effect: "effect.test.missing".into(),
            ..spot(0.0, 0.0, 4)
        },
    ]);
    let snapshot = step(&mut d, 5, &[]);
    assert_eq!(snapshot.scenery.as_ref().map(|s| s.len()), Some(3));
    let view = canopy_render::camera::CameraView::look_at(
        Vec3::new(0.0, 30.0, 20.0),
        Vec3::ZERO,
        0.8,
        16.0 / 9.0,
        0.5,
        200.0,
    );
    let planes = canopy_render::camera::frustum_planes(view.view_projection);
    let mut evaluator = EffectEvaluator::new(d.effect_table().clone());
    let (mut frame, mut models) = (EffectFrame::default(), Vec::new());
    let eye = Some(view.eye);
    // A spot dropped from the view lets its particles live out their lives first.
    let mut draws = |budget: u32, tick: f64, frame: &mut EffectFrame| {
        evaluator.set_scenery_view(Some(planes), budget);
        evaluator.frame(None, &snapshot, 1.0, tick, eye, frame, &mut models);
        frame.graph.draws.len()
    };
    assert_eq!(draws(8, 5.0, &mut frame), 2, "the two on screen");
    for tick in [15.0, 25.0, 35.0] {
        draws(1, tick, &mut frame);
    }
    assert_eq!(draws(1, 45.0, &mut frame), 1);
    // The nearest to the eye is the one at the origin: its instance's emitter stands there.
    let step = frame.graph.steps.last().expect("simulated");
    assert_eq!(step.layer.emitter[3][0], 0.0);
    for tick in [55.0, 65.0, 75.0] {
        draws(0, tick, &mut frame);
    }
    assert_eq!(draws(0, 85.0, &mut frame), 0);
}

#[test]
fn a_cue_starts_after_its_delay_and_ends_after_its_life() {
    let mut d = director(
        vec![effect("effect.test.ring", false, vec![drawn(None)])],
        json!([{"id": "b", "effect": "effect.test.ring", "event": "released", "anchor": "target"}]),
    );
    let events = [event(1, 10, EventKind::Released, 7)];
    let snapshot = step(&mut d, 10, &events);
    assert_eq!(snapshot.cues.len(), 1);
    let cue = &snapshot.cues[0];
    // 0.1 s = 4 ticks after the event; the root stands on the event point.
    assert_eq!(cue.start, 14.0);
    assert!((cue.root - Vec3::new(10.0, 1.0 + ROOT_LIFT, 20.0)).length() < 1e-5);
    let table = d.effect_table().clone();
    assert!(cue_time(&table, cue, 13.9).is_none());
    assert_eq!(cue_time(&table, cue, 14.0).unwrap().age, 0.0);
    assert!((cue_time(&table, cue, 34.0).unwrap().age - 0.5).abs() < 1e-6);
    // Events already played do not replay.
    assert_eq!(step(&mut d, 20, &events).cues.len(), 1);
    // Its effect's second and its particles' half second are over at tick 74.
    assert!(cue_time(&table, cue, 74.0).is_none());
    assert!(step(&mut d, 74, &events).cues.is_empty());
}

#[test]
fn finite_bindings_of_looping_effects_end_after_one_period() {
    let mut d = director(
        vec![effect("effect.test.loop", true, vec![drawn(None)])],
        json!([{"id": "b", "effect": "effect.test.loop", "event": "released", "anchor": "caster"}]),
    );
    let snapshot = step(&mut d, 0, &[event(1, 0, EventKind::Released, 3)]);
    let cue = &snapshot.cues[0];
    assert_eq!(cue.finite_end, Some(44.0));
    let table = d.effect_table().clone();
    assert!(cue_time(&table, cue, 30.0).is_some());
    assert!(cue_time(&table, cue, 44.0).is_none());
}

#[test]
fn status_cues_last_while_the_status_does_and_auras_pulse() {
    let mut d = director(
        vec![
            effect("effect.test.aura", false, vec![drawn(None)]),
            effect("effect.test.held", false, vec![drawn(None)]),
        ],
        json!([
            {"id": "a", "effect": "effect.test.aura", "event": "statusApplied", "anchor": "target"},
            {"id": "h", "effect": "effect.test.held", "event": "statusApplied", "anchor": "target",
             "lifetime": "status"},
        ]),
    );
    let status = |aura| StatusSighting {
        entity: 5,
        ability: 0,
        status: "blessed".into(),
        source: 1,
        started: 300,
        expires: 900,
        aura,
        at: Vec3::new(3.0, 0.0, 4.0),
    };
    let seen = |tick, statuses: Vec<StatusSighting>| Sightings {
        tick,
        statuses,
        ..Sightings::default()
    };
    let s = d.step(&seen(410, vec![status(true)]), &Nowhere);
    assert_eq!(s.cues.len(), 2);
    // The finite layer pulses from the last multiple of 200 ticks; the status layer holds.
    let finite = s.cues.iter().find(|c| !c.status_lifetime).unwrap();
    let held = s.cues.iter().find(|c| c.status_lifetime).unwrap();
    assert_eq!(finite.start, 404.0);
    assert_eq!(held.start, 4.0);
    // Still one cue per holder and layer while the status lasts.
    assert_eq!(
        d.step(&seen(411, vec![status(true)]), &Nowhere).cues.len(),
        2
    );
    // The status ends: so do its cues.
    assert!(d.step(&seen(412, vec![]), &Nowhere).cues.is_empty());
}

/// Units standing at known places.
struct Standing(Vec<(u32, Vec3)>);

impl EffectScene for Standing {
    fn anchor(&self, entity: u32) -> Option<Vec3> {
        self.0.iter().find(|(e, _)| *e == entity).map(|(_, at)| *at)
    }
    fn socket(&self, _: u32, _: &str) -> Option<(Vec3, Quat)> {
        None
    }
    fn floor(&self, _: Milli, _: Option<&str>) -> f32 {
        0.0
    }
    fn missile_pose(&self, _: u32) -> Option<(Vec3, Vec3)> {
        None
    }
}

#[test]
fn a_layers_ends_follow_the_units_it_runs_between() {
    let mut d = director(
        vec![effect("effect.test.beam", false, vec![drawn(None)])],
        json!([{"id": "b", "effect": "effect.test.beam", "event": "impact", "anchor": "target"}]),
    );
    // The caster (1) stands far behind; a chain's hop leaves unit 3 for unit 2.
    let mut scene = Standing(vec![
        (1, Vec3::new(-20.0, 0.0, 0.0)),
        (2, Vec3::new(10.0, 0.0, 0.0)),
        (3, Vec3::new(4.0, 0.0, 0.0)),
    ]);
    let cast = event(1, 10, EventKind::Impact, 7);
    let mut hop = event(2, 10, EventKind::Impact, 8);
    hop.source = EntityId(3);
    let events = [cast, hop];
    let mut sightings = Sightings {
        tick: 10,
        events: &events,
        ..Sightings::default()
    };
    let snapshot = d.step(&sightings, &scene);
    assert_eq!(snapshot.cues.len(), 2);
    assert_eq!(snapshot.cues[0].origin, Vec3::new(-20.0, 0.0, 0.0));
    assert_eq!(snapshot.cues[1].origin, Vec3::new(4.0, 0.0, 0.0));
    // Both ends stay on their units as they move.
    scene.0[1].1 = Vec3::new(12.0, 0.0, 1.0);
    scene.0[2].1 = Vec3::new(5.0, 0.0, -1.0);
    sightings.tick = 11;
    let snapshot = d.step(&sightings, &scene);
    assert_eq!(snapshot.cues[1].origin, Vec3::new(5.0, 0.0, -1.0));
    assert_eq!(snapshot.cues[1].destination, Vec3::new(12.0, 0.0, 1.0));
}

#[test]
fn a_cancelled_cast_ends_its_cues() {
    let mut d = director(
        vec![effect(
            "effect.test.charge",
            false,
            vec![test_layer("held", false, true)],
        )],
        json!([{"id": "b", "effect": "effect.test.charge", "event": "accepted", "anchor": "caster"}]),
    );
    let events = [
        event(1, 0, EventKind::Accepted, 9),
        event(2, 0, EventKind::Accepted, 10),
    ];
    assert_eq!(step(&mut d, 0, &events).cues.len(), 2);
    let mut later = events.to_vec();
    later.push(event(3, 5, EventKind::Cancelled, 9));
    let s = step(&mut d, 5, &later);
    assert_eq!(s.cues.len(), 1);
    assert_eq!(s.cues[0].seed, 10);
}

#[test]
fn effect_lights_and_cues_are_budgeted() {
    let mut d = director(
        vec![effect(
            "effect.test.lamp",
            false,
            vec![test_layer("lamp", true, false)],
        )],
        json!([{"id": "b", "effect": "effect.test.lamp", "event": "released", "anchor": "target"}]),
    );
    let events: Vec<AbilityEvent> = (1..=10)
        .map(|i| event(i, 0, EventKind::Released, i))
        .collect();
    assert_eq!(step(&mut d, 0, &events).cues.len(), MAX_LIGHTS);
}

/// A Sound node's sound is asked for while its particle lives, as one held sound of its
/// cue, and let go when the particle dies (CFA-1: audio has no director of its own).
#[test]
fn a_sound_is_heard_while_its_particle_lives() {
    let mut d = director(
        vec![effect(
            "effect.test.hum",
            false,
            vec![test_layer("hum", false, false)],
        )],
        json!([{"id": "b", "effect": "effect.test.hum", "event": "released", "anchor": "target"}]),
    );
    let events = [event(1, 0, EventKind::Released, 1)];
    let heard = |d: &mut EffectDirector, tick| {
        step(d, tick, &events);
        d.take_sounds()
    };
    let first = heard(&mut d, 0);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].sound, "sound.test.hum");
    assert_eq!(first[0].at, [10.0, 20.0]);
    // The same particle holds the same sound; its half-second life ends by tick 20.
    assert_eq!(heard(&mut d, 10)[0].hold, first[0].hold);
    assert!(heard(&mut d, 21).is_empty());
}

/// The fight's own moments play the rules' effects: a blow's sparks turned away from its
/// striker and as large as the blow.
#[test]
fn hits_play_the_fight_effects() {
    let mut d = director(
        vec![effect("effect.test.spark", false, vec![drawn(None)])],
        json!([]),
    );
    d.fight.hit_spark = d.find("effect.test.spark");
    d.spark(Spark {
        entity: 4,
        position: Vec3::new(1.0, 2.0, 3.0),
        tick: 5.0,
        angle: std::f32::consts::FRAC_PI_2,
        power: 1.0,
    });
    let s = step(&mut d, 5, &[]);
    assert_eq!(s.cues.len(), 1);
    assert_eq!(s.cues[0].scale, 2.0);
    let forward = s.cues[0].rotation * Vec3::Z;
    assert!((forward - Vec3::X).length() < 1e-5, "{forward}");
}

#[test]
fn an_effect_outside_the_reach_loads_when_it_first_shows_and_draws_the_same() {
    let mut d = director(
        vec![
            effect("effect.test.a", false, vec![drawn(Some("a.png"))]),
            effect("effect.test.b", false, vec![drawn(Some("b.png"))]),
            effect("effect.test.c", false, vec![drawn(Some("c.png"))]),
        ],
        json!([
            {"id": "a", "effect": "effect.test.a", "event": "released", "anchor": "target"},
            {"id": "b", "effect": "effect.test.b", "event": "released", "anchor": "target"},
        ]),
    );
    let snapshot = step(&mut d, 0, &[event(1, 0, EventKind::Released, 1)]);
    let table = d.effect_table().clone();
    let a = table.find("effect.test.a").unwrap() as u16;
    let mut all = EffectEvaluator::new(table.clone());
    let mut reached = EffectEvaluator::reaching(table, Some(&BTreeSet::from([a])));
    // Textures keep their places; only the reached effect's is wanted up front.
    assert_eq!(reached.textures(), all.textures());
    assert_eq!(reached.wanted_textures(), [true, false, false]);
    assert!(!reached.take_grown());
    let misses = frame::effects_outside_reach();
    let (mut ours, mut theirs) = (EffectFrame::default(), EffectFrame::default());
    let mut models = Vec::new();
    reached.frame(None, &snapshot, 1.0, 10.0, None, &mut ours, &mut models);
    all.frame(None, &snapshot, 1.0, 10.0, None, &mut theirs, &mut models);
    // The cue of b loaded it (counted as a miss); c, which nothing played, stays out.
    assert!(reached.take_grown());
    assert_eq!(reached.wanted_textures(), [true, true, false]);
    assert!(frame::effects_outside_reach() > misses);
    assert_eq!(ours.graph.draws, theirs.graph.draws);
    assert_eq!(ours.graph.steps, theirs.graph.steps);
}

/// A passive re-applying its status every few ticks (a new cast each time) still shows
/// the status once.
#[test]
fn a_status_refreshed_by_new_casts_shows_once() {
    let mut d = director(
        vec![effect("effect.test.held", false, vec![drawn(None)])],
        json!([{"id": "h", "effect": "effect.test.held", "event": "statusApplied",
                "anchor": "target", "lifetime": "status"}]),
    );
    let sighting = StatusSighting {
        entity: 2,
        ability: 0,
        status: "watch".into(),
        source: 1,
        started: 0,
        expires: 900,
        aura: false,
        at: Vec3::ZERO,
    };
    let mut cues = 0;
    for (n, tick) in [10, 20, 30, 40].into_iter().enumerate() {
        let mut applied = event(n as u32 + 1, tick, EventKind::StatusApplied, 100 + n as u32);
        applied.status = Some("watch".into());
        let events = [applied];
        let seen = Sightings {
            tick,
            events: &events,
            statuses: vec![sighting.clone()],
            ..Sightings::default()
        };
        cues = d.step(&seen, &Nowhere).cues.len();
    }
    assert_eq!(cues, 1);
}
