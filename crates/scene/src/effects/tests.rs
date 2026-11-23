//! Effect timing and evaluation on test-owned effects.

use super::frame::{EffectEvaluator, cue_motion, cue_time, envelope};
use super::*;
use canopy_assets::{
    CookedCueMotion, CookedEffect, CookedEmitter, CookedPulse, Easing, EffectBlend, EffectLayer,
};
use canopy_render::effects::EffectFrame;
use canopy_sim::{
    abilities::{AbilityId, events::EventPoint},
    entity::EntityId,
};
use serde_json::json;

fn layer(motion: Motion, primitive: Primitive) -> EffectLayer {
    EffectLayer {
        graph: None,
        id: "layer".into(),
        primitive,
        motion,
        start: 0.1,
        duration: 0.5,
        sustain: false,
        at_source: false,
        follow: false,
        offset: [0.0; 3],
        color: [1.0, 0.5, 0.0],
        accent: [1.0; 3],
        count: 1,
        size: 2.0,
        height: 0.5,
        intensity: None,
        core: 0.0,
        lit: false,
        subsurface: 0.0,
        spread: None,
        length: None,
        arc_height: 0.0,
        blend: EffectBlend::Additive,
        ground: false,
        disc: false,
        texture: None,
        flipbook: None,
        model: None,
        attachment: None,
        emitter: None,
        cue_motion: None,
        trail: None,
        rain: None,
        rides: None,
        ribbon: None,
        ramp: None,
        opacity_curve: None,
        scale_curve: None,
        soft: None,
        forks: 0,
    }
}

fn effect(id: &str, looping: bool, layers: Vec<EffectLayer>) -> CookedEffect {
    CookedEffect {
        id: id.into(),
        duration: 1.0,
        looping,
        layers,
        graphs: Vec::new(),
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

/// Scenery effects (D118) play on screen only, the nearest first within the budget, as if
/// they had always looped; the same spot at the same time looks the same.
#[test]
fn scenery_effects_play_on_screen_within_their_budget() {
    let flame = layer(Motion::Glow, Primitive::Decal);
    let mut d = director(
        vec![effect(
            "effect.test.flame",
            true,
            vec![EffectLayer {
                sustain: true,
                ..flame
            }],
        )],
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
    evaluator.set_scenery_view(Some(planes), 8);
    evaluator.frame(None, &snapshot, 1.0, 5.0, eye, &mut frame, &mut models);
    assert_eq!(frame.emitters.len(), 2, "the two on screen");
    let first = frame.emitters.clone();
    evaluator.frame(None, &snapshot, 1.0, 5.0, eye, &mut frame, &mut models);
    assert_eq!(frame.emitters, first);
    evaluator.set_scenery_view(Some(planes), 1);
    evaluator.frame(None, &snapshot, 1.0, 5.0, eye, &mut frame, &mut models);
    assert_eq!(frame.emitters.len(), 1);
    assert_eq!(frame.emitters[0].position[0], 0.0, "the nearest to the eye");
    evaluator.set_scenery_view(Some(planes), 0);
    evaluator.frame(None, &snapshot, 1.0, 5.0, eye, &mut frame, &mut models);
    assert!(frame.emitters.is_empty());
}

#[test]
fn a_cue_starts_after_its_delay_and_ends_after_its_life() {
    let mut d = director(
        vec![effect(
            "effect.test.ring",
            false,
            vec![layer(Motion::Ring, Primitive::Decal)],
        )],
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
    assert_eq!(cue_time(&table, cue, 14.0).unwrap().t, 0.0);
    assert!((cue_time(&table, cue, 24.0).unwrap().t - 0.5).abs() < 1e-6);
    // Events already played do not replay.
    assert_eq!(step(&mut d, 20, &events).cues.len(), 1);
    // Its 20-tick life is over at tick 34.
    assert!(cue_time(&table, cue, 34.0).is_none());
    assert!(step(&mut d, 34, &events).cues.is_empty());
}

#[test]
fn finite_bindings_of_looping_effects_end_after_one_period() {
    let mut d = director(
        vec![effect(
            "effect.test.loop",
            true,
            vec![layer(Motion::Glow, Primitive::Decal)],
        )],
        json!([{"id": "b", "effect": "effect.test.loop", "event": "released", "anchor": "caster"}]),
    );
    let snapshot = step(&mut d, 0, &[event(1, 0, EventKind::Released, 3)]);
    let cue = &snapshot.cues[0];
    assert_eq!(cue.finite_end, Some(44.0));
    let table = d.effect_table().clone();
    assert!((cue_time(&table, cue, 14.0).unwrap().t - 0.5).abs() < 1e-6);
    assert!(cue_time(&table, cue, 44.0).is_none());
}

#[test]
fn status_cues_last_while_the_status_does_and_auras_pulse() {
    let mut d = director(
        vec![
            effect(
                "effect.test.aura",
                false,
                vec![layer(Motion::Ring, Primitive::Decal)],
            ),
            effect(
                "effect.test.held",
                false,
                vec![layer(Motion::Glow, Primitive::Decal)],
            ),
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
fn a_graph_layers_ends_follow_the_units_it_runs_between() {
    let mut graph = layer(Motion::Graph, Primitive::Graph);
    graph.graph = Some(0);
    graph.height = 0.0;
    let mut d = director(
        vec![effect("effect.test.beam", false, vec![graph])],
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
            vec![EffectLayer {
                graph: None,
                sustain: true,
                ..layer(Motion::Billboard, Primitive::Particle)
            }],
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
            vec![layer(Motion::Light, Primitive::Light)],
        )],
        json!([{"id": "b", "effect": "effect.test.lamp", "event": "released", "anchor": "target"}]),
    );
    let events: Vec<AbilityEvent> = (1..=10)
        .map(|i| event(i, 0, EventKind::Released, i))
        .collect();
    assert_eq!(step(&mut d, 0, &events).cues.len(), MAX_LIGHTS);
}

#[test]
fn the_envelope_and_cue_motion_follow_the_old_curves() {
    assert!((envelope(0.0, false) - 0.2).abs() < 1e-6);
    assert!((envelope(0.5, false) - 0.5f32.powf(1.2)).abs() < 1e-6);
    assert_eq!(envelope(1.0, false), 0.0);
    assert_eq!(envelope(0.7, true), 1.0);
    let motion = CookedCueMotion {
        rotation: Some((2.0, -1.0, 0.0)),
        scale: Some(CookedPulse {
            period: 1.0,
            min: 1.0,
            max: 2.0,
            easing: Easing::Sine,
            phase: 0.0,
        }),
        opacity: None,
    };
    let m = cue_motion(Some(&motion), 0.5);
    // Half a turn clockwise, and the sine pulse at its peak.
    assert!((m.rotation + std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    assert!((m.scale - 2.0).abs() < 1e-5);
    assert_eq!(m.opacity, 1.0);
}

#[test]
fn draws_follow_textures_not_effect_counts() {
    let textured = |id: &str, texture: &str| {
        let mut l = layer(Motion::Burst, Primitive::Particle);
        l.texture = Some(texture.into());
        l.count = 9;
        effect(id, false, vec![l])
    };
    let mut emitter = layer(Motion::Emitter, Primitive::Particle);
    emitter.count = 24;
    emitter.emitter = Some(CookedEmitter {
        burst: false,
        lifetime: 0.5,
        rate: 5.0,
        speed: 1.0,
        speed_variation: 0.0,
        direction: [0.0, 1.0, 0.0],
        cone: 0.5,
        gravity: 0.0,
        drag: 0.0,
        spawn_radius: 0.0,
        start_size: 0.2,
        end_size: 0.0,
        spin: 0.0,
        fade_in: 0.0,
        fade_out: 0.0,
        stretch: 0.0,
        ..Default::default()
    });
    let mut d = director(
        vec![
            textured("effect.test.a", "spark.png"),
            textured("effect.test.b", "spark.png"),
            effect("effect.test.c", false, vec![emitter]),
        ],
        json!([
            {"id": "a", "effect": "effect.test.a", "event": "released", "anchor": "target"},
            {"id": "b", "effect": "effect.test.b", "event": "released", "anchor": "target"},
            {"id": "c", "effect": "effect.test.c", "event": "released", "anchor": "target"},
        ]),
    );
    let events: Vec<AbilityEvent> = (1..=30)
        .map(|i| event(i, 0, EventKind::Released, i))
        .collect();
    let snapshot = step(&mut d, 0, &events);
    assert_eq!(snapshot.cues.len(), 90);
    let mut evaluator = EffectEvaluator::new(d.effect_table().clone());
    assert_eq!(evaluator.textures(), ["spark.png".to_owned()]);
    let mut frame = EffectFrame::default();
    let mut models = Vec::new();
    evaluator.frame(None, &snapshot, 1.0, 10.0, None, &mut frame, &mut models);
    // 60 textured bursts share one draw; 30 untextured emitters another.
    assert_eq!(frame.draws.len(), 2);
    assert_eq!(frame.emitters.len(), 90);
    assert_eq!(frame.parts.len(), 60 * 9 + 30 * 24);
    // A continuous emitter 6 ticks (0.15 s) in has emitted ⌊0.15 · 5⌋ = 0 particles; at
    // 1 s, 2 (its 0.5 s duration caps emission).
    let emitter = frame
        .emitters
        .iter()
        .find(|e| e.ints[0] == canopy_render::effects::kind::EMITTER)
        .unwrap();
    assert_eq!(emitter.times[3], 0.0);
    evaluator.frame(None, &snapshot, 1.0, 40.0, None, &mut frame, &mut models);
    let emitter = frame
        .emitters
        .iter()
        .find(|e| e.ints[0] == canopy_render::effects::kind::EMITTER)
        .unwrap();
    assert_eq!(emitter.times[3], 2.0);
}

#[test]
fn damage_effects_take_a_capped_share_after_the_cues() {
    use super::frame::{
        DAMAGE_PARTS, DRAWN_FIRES, DRAWN_HIT_DUST, FLAME_PARTS, HIT_DUST_PARTS, SMOKE_PARTS,
    };
    use canopy_render::effects::kind;
    let mut d = director(
        vec![effect(
            "effect.test.a",
            false,
            vec![layer(Motion::Burst, Primitive::Particle)],
        )],
        json!([{"id": "a", "effect": "effect.test.a", "event": "released", "anchor": "target"}]),
    );
    // Far more burning spots and blows than are drawn, all over the map.
    for i in 0..200u32 {
        d.hit_dust(HitDust {
            position: Vec3::new(i as f32, 1.0, 0.0),
            tick: 0.0,
            direction: Vec3::X,
            lift: 1.0,
            power: 1.0,
            seed: i,
        });
    }
    d.burn((0..600u32).map(|i| Fire {
        entity: i / 4,
        position: Vec3::new(0.0, 3.0, i as f32),
        size: 1.0,
        severity: (i % 10) as f32 / 9.0,
        seed: i,
        rank: (i % 4) as u8,
    }));
    let events = [event(1, 0, EventKind::Released, 1)];
    let snapshot = step(&mut d, 5, &events);
    assert_eq!(snapshot.fires.len(), MAX_FIRES);
    let mut evaluator = EffectEvaluator::new(d.effect_table().clone());
    let mut frame = EffectFrame::default();
    let mut models = Vec::new();
    let eye = Some(Vec3::new(0.0, 30.0, 0.0));
    evaluator.frame(None, &snapshot, 1.0, 6.0, eye, &mut frame, &mut models);
    let of = |k: u32| frame.emitters.iter().filter(|e| e.ints[0] == k).count();
    // The cue's burst is drawn first and whole.
    assert_eq!(of(kind::BURST), 1);
    let dust = of(kind::DUST);
    let flames = of(kind::FLAME);
    assert_eq!(dust, DRAWN_HIT_DUST);
    assert_eq!(flames, of(kind::SMOKE));
    assert!(flames <= DRAWN_FIRES);
    let damage = dust * HIT_DUST_PARTS as usize + flames * (FLAME_PARTS + SMOKE_PARTS) as usize;
    assert!(damage <= DAMAGE_PARTS);
    assert_eq!(frame.parts.len(), damage + 1);
    // The nearest are drawn: the 64 bursts nearest the eye.
    assert!(
        frame
            .emitters
            .iter()
            .filter(|e| e.ints[0] == kind::DUST)
            .all(|e| e.position[0] < DRAWN_HIT_DUST as f32)
    );
    // More burn than are drawn: each building's first flame, the nearest buildings first.
    let drawn: Vec<f32> = frame
        .emitters
        .iter()
        .filter(|e| e.ints[0] == kind::FLAME)
        .map(|e| e.position[2])
        .collect();
    assert_eq!(drawn.len(), DRAWN_FIRES);
    assert!(
        drawn
            .iter()
            .all(|&z| z % 4.0 == 0.0 && z < 4.0 * DRAWN_FIRES as f32)
    );
    // Flames come last, over the smoke; one fire light at most.
    let last = frame.draws.last().unwrap();
    let first = frame.parts[last.first as usize];
    assert_eq!(frame.emitters[(first >> 8) as usize].ints[0], kind::FLAME);
    assert!(frame.lights.len() <= 1);
}

#[test]
fn rain_falls_its_duration_over_its_speed_and_lands_with_the_delivery() {
    let mut rain = layer(Motion::Rain, Primitive::Particle);
    rain.start = 0.0;
    rain.duration = 0.5;
    rain.count = 6;
    rain.texture = Some("shard.png".into());
    rain.spread = Some(3.0);
    rain.rain = Some(canopy_assets::CookedRain {
        speed: 2.0,
        launch_delay: 0.1,
        back: [0.0, 1.0, 0.0],
        impact: Some(canopy_assets::CookedImpact {
            duration: 0.25,
            count: 4,
            size: 0.2,
            spread: 1.0,
            height: 0.5,
            color: [1.0; 3],
            accent: [1.0; 3],
        }),
    });
    let mut d = director(
        vec![effect("effect.test.rain", false, vec![rain])],
        json!([
            {"id": "a", "effect": "effect.test.rain", "event": "released", "anchor": "target"},
            {"id": "b", "effect": "effect.test.rain", "event": "projectile", "anchor": "target",
             "durationFrom": "delivery"},
        ]),
    );
    let mut delivered = event(2, 0, EventKind::Projectile, 8);
    delivered.duration_ticks = Some(40);
    let events = [event(1, 0, EventKind::Released, 7), delivered];
    let snapshot = step(&mut d, 0, &events);
    let (plain, timed) = (&snapshot.cues[0], &snapshot.cues[1]);
    // 20 ticks over a fall speed of 2: a 10-tick fall from the event.
    assert_eq!((plain.start, plain.duration), (0.0, 10.0));
    // The delivery's 40 ticks fall in 20, starting late so the drops land as it ends.
    assert_eq!((timed.start, timed.duration), (20.0, 20.0));
    // A drop may launch 4 ticks late and splashes for 10 more.
    let table = d.effect_table().clone();
    assert!(cue_time(&table, plain, 23.9).is_some());
    assert!(cue_time(&table, plain, 24.0).is_none());
    // Shards, flashes and splashes: three emitters, a part per drop and per fragment.
    let mut evaluator = EffectEvaluator::new(table);
    let mut frame = EffectFrame::default();
    let mut models = Vec::new();
    let only = EffectSnapshot {
        cues: vec![plain.clone()],
        ..snapshot.clone()
    };
    evaluator.frame(None, &only, 1.0, 5.0, None, &mut frame, &mut models);
    use canopy_render::effects::kind;
    let kinds: Vec<u32> = frame.emitters.iter().map(|e| e.ints[0]).collect();
    assert_eq!(kinds, [kind::RAIN, kind::RAIN_FLASH, kind::RAIN_SPLASH]);
    assert_eq!(frame.parts.len(), 6 + 6 + 24);
}

#[test]
fn rain_drops_land_on_their_disc() {
    for i in 0..16 {
        let (landing, delay) = super::frame::rain_drop(77, i, 16, 4.0, 0.2);
        assert!(landing.x.hypot(landing.z) <= 4.0 + 1e-4, "{landing:?}");
        assert!((0.0..=0.2).contains(&delay));
    }
    // The same seed lands the same way (the shader hashes alike).
    assert_eq!(
        super::frame::rain_drop(77, 3, 16, 4.0, 0.2),
        super::frame::rain_drop(77, 3, 16, 4.0, 0.2)
    );
}

#[test]
fn world_space_particles_ride_a_falling_layer_and_stay_behind_it() {
    use canopy_assets::{CookedRain, CookedRibbon};
    use canopy_render::effects::{PATH_SAMPLES, flag, kind};
    // A shard falls 10 m over 0.5 s; fire riding it is born along its fall.
    let mut rain = layer(Motion::Rain, Primitive::Particle);
    rain.id = "drop".into();
    rain.start = 0.0;
    rain.height = 10.0;
    rain.spread = Some(0.0);
    rain.texture = Some("spark.png".into());
    rain.rain = Some(CookedRain {
        speed: 1.0,
        launch_delay: 0.0,
        back: [0.0, 1.0, 0.0],
        impact: None,
    });
    let mut fire = layer(Motion::Emitter, Primitive::Particle);
    fire.id = "fire".into();
    fire.start = 0.0;
    fire.height = 0.0;
    fire.count = 64;
    fire.rides = Some(0);
    fire.emitter = Some(CookedEmitter {
        lifetime: 1.0,
        rate: 100.0,
        direction: [0.0, 1.0, 0.0],
        world: true,
        ..Default::default()
    });
    let mut strip = layer(Motion::Ribbon, Primitive::Particle);
    strip.id = "strip".into();
    strip.start = 0.0;
    strip.height = 0.0;
    strip.rides = Some(0);
    strip.ribbon = Some(CookedRibbon {
        duration: 0.25,
        width: 1.0,
        tile: 0.0,
        scroll: 0.0,
        colour: None,
        opacity: None,
        width_curve: None,
        additive: None,
    });
    let mut d = director(
        vec![effect("effect.test.fall", false, vec![rain, fire, strip])],
        json!([{"id": "fall", "effect": "effect.test.fall", "event": "released", "anchor": "target"}]),
    );
    let snapshot = step(&mut d, 0, &[event(1, 0, EventKind::Released, 1)]);
    let table = d.effect_table().clone();
    let riding = snapshot.cues.iter().find(|c| c.layer == 1).unwrap();
    // The emitter is where the shard is: at the top when it starts, on the ground at the end.
    let top = super::frame::emitter_at(&table, riding, 0.0);
    let bottom = super::frame::emitter_at(&table, riding, 20.0);
    assert!((top.y - bottom.y - 10.0).abs() < 0.05, "{top} → {bottom}");
    let mut evaluator = EffectEvaluator::new(table);
    let mut frame = EffectFrame::default();
    let mut models = Vec::new();
    // Halfway down, the emitter's path back to its first births is in the frame, oldest
    // (highest) first.
    evaluator.frame(None, &snapshot, 1.0, 10.0, None, &mut frame, &mut models);
    let e = frame
        .emitters
        .iter()
        .find(|e| e.ints[0] == kind::EMITTER)
        .unwrap();
    assert_ne!(e.ints[1] & flag::WORLD, 0);
    // A sample every 25 ms of the 0.25 s of births so far.
    let n = e.ints2[3] as usize;
    assert!((8..=PATH_SAMPLES as usize).contains(&n), "{n}");
    let path = &frame.paths[e.ints2[2] as usize..][..n];
    assert!(path[0][1] > path[n - 1][1] + 4.0, "{path:?}");
    assert!(path.windows(2).all(|p| p[0][1] >= p[1][1]));
    // The ribbon is a textured strip along the same fall.
    assert!(!frame.ribbon_draws.is_empty());
    let strips = &frame.ribbons[frame.ribbon_draws[0].first as usize..];
    assert!(strips.iter().all(|r| r.color[3] == 2.0) && !strips.is_empty());
}

#[test]
fn trails_ride_a_weapon_flight_and_outlive_its_missile() {
    use super::Play;
    use canopy_assets::CookedRibbon;
    // A weapon's launch effect: an invisible missile carrying a ribbon and world-space motes.
    let mut path = layer(Motion::Missile, Primitive::Particle);
    path.id = "path".into();
    path.start = 0.0;
    path.height = 0.0;
    path.intensity = Some(0.0);
    let mut motes = layer(Motion::Emitter, Primitive::Particle);
    motes.id = "motes".into();
    motes.start = 0.0;
    motes.height = 0.0;
    motes.count = 16;
    motes.rides = Some(0);
    motes.emitter = Some(CookedEmitter {
        lifetime: 0.5,
        rate: 30.0,
        direction: [0.0, 1.0, 0.0],
        world: true,
        ..Default::default()
    });
    let mut tail = layer(Motion::Ribbon, Primitive::Particle);
    tail.id = "tail".into();
    tail.start = 0.0;
    tail.height = 0.0;
    tail.rides = Some(0);
    tail.ribbon = Some(CookedRibbon {
        duration: 0.2,
        width: 0.5,
        tile: 1.0,
        scroll: 0.0,
        colour: None,
        opacity: None,
        width_curve: None,
        additive: None,
    });
    let table = Arc::new(EffectTable {
        effects: vec![effect("effect.test.shot", false, vec![path, motes, tail])],
    });
    let mut d = EffectDirector::bind(table.clone(), &[], BTreeMap::new(), |_| None);
    // 20 m east over 20 ticks.
    let cues = d.play_flight(
        Play {
            effect: 0,
            tick: 0.0,
            seed: 7,
            at: Vec3::new(20.0, 1.0, 0.0),
            from: Some(Vec3::new(0.0, 1.0, 0.0)),
            radius: None,
        },
        20.0,
        None,
    );
    assert_eq!(cues.len(), 3);
    let snapshot = step(&mut d, 10, &[]);
    let riding = snapshot.cues.iter().find(|c| c.layer == 1).unwrap();
    // The trail's emitter flies with the shot: halfway at tick 10.
    let at = super::frame::emitter_at(&table, riding, 10.0);
    assert!((at.x - 10.0).abs() < 0.1, "{at}");
    let mut evaluator = EffectEvaluator::new(table.clone());
    let mut frame = EffectFrame::default();
    let mut models = Vec::new();
    evaluator.frame(None, &snapshot, 1.0, 10.0, None, &mut frame, &mut models);
    // The invisible path draws nothing; the motes and the strip do.
    assert!(
        frame
            .emitters
            .iter()
            .all(|e| e.ints[0] != canopy_render::effects::kind::MISSILE)
    );
    assert!(!frame.ribbon_draws.is_empty());
    // The missile hits and its cues are stopped: what it shed lives on a while.
    d.stop(&cues);
    let after = step(&mut d, 21, &[]);
    assert!(
        after
            .cues
            .iter()
            .any(|c| c.layer == 1 && c.ride_end.is_some())
    );
    assert!(after.cues.iter().all(|c| c.layer != 0));
    let gone = step(&mut d, 60, &[]);
    assert!(gone.cues.is_empty());
}

#[test]
fn an_effect_outside_the_reach_loads_when_it_first_shows_and_draws_the_same() {
    let textured = |id: &str, texture: &str| {
        let mut l = layer(Motion::Burst, Primitive::Particle);
        l.texture = Some(texture.into());
        l.count = 9;
        effect(id, false, vec![l])
    };
    let mut d = director(
        vec![
            textured("effect.test.a", "a.png"),
            textured("effect.test.b", "b.png"),
            textured("effect.test.c", "c.png"),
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
    assert_eq!(ours.draws, theirs.draws);
    assert_eq!(ours.emitters, theirs.emitters);
    assert_eq!(ours.parts, theirs.parts);
}

/// A passive re-applying its status every few ticks (a new cast each time) still shows
/// the status once.
#[test]
fn a_status_refreshed_by_new_casts_shows_once() {
    let mut d = director(
        vec![effect(
            "effect.test.held",
            false,
            vec![layer(Motion::Glow, Primitive::Decal)],
        )],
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
