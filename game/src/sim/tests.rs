//! The mailbox, the render clock, the observer rows and the simulation thread end to end.

use super::*;
use canopy_net::Session;
use canopy_scene::live::Presenter;

fn empty_view(tick: u32) -> View {
    View {
        tick,
        owner: None,
        entities: Vec::new(),
        scenery: Default::default(),
        fog: None,
        facts: Vec::new(),
        deaths: Vec::new(),
        objectives: Default::default(),
        mission: None,
        outcome: None,
        won: None,
        colony: None,
        deliveries: Vec::new(),
        denies: Vec::new(),
        battle: Default::default(),
        ai: Vec::new(),
        spells: Default::default(),
        pings: Vec::new(),
        defeated: Vec::new(),
        away: Vec::new(),
        commanded: Vec::new(),
        network: Default::default(),
    }
}

fn snapshot(tick: u32) -> Arc<Snapshot> {
    Arc::new(Snapshot {
        presentation: Presentation {
            tick,
            ..Default::default()
        },
        view: Arc::new(empty_view(tick)),
        ai: None,
        held: Arc::default(),
        scene: None,
        colonies: None,
        epoch: Instant::now(),
        origin: 0,
        tick_length: TICK,
        cost: TickCost::default(),
        slowdowns: 0,
        decided: false,
        generation: 0,
    })
}

#[test]
fn shot_subjects_resolve_by_placement_and_by_number() {
    let map = ai_fixture::skirmish(vec![], vec![]);
    let world = ai_fixture::world(&map, false);
    let placed = world
        .state()
        .entities
        .iter()
        .find(|e| e.placement.as_deref().is_some_and(|p| !p.is_empty()))
        .expect("a placed entity");
    let key = placed.placement.clone().unwrap();
    assert_eq!(named(&world, &key).map(|e| e.id), Some(placed.id));
    // A unit the engine made goes by its number in scripts (`#<n>`).
    let last = world.state().entities.iter().last().expect("entities");
    let number = format!("#{}", last.id.0);
    assert_eq!(named(&world, &number).map(|e| e.id), Some(last.id));
}

#[test]
fn observer_rows_count_units_and_tell_fallen_and_reviving_heroes() {
    use canopy_sim::{economy::RevivalEntry, economy::RevivalQueue, entity::EntityId};
    let map = ai_fixture::skirmish(vec![], vec![]);
    let mut world = ai_fixture::world(&map, false);
    ai_fixture::run(&mut world, 2);
    let owner = Owner::Player(1);
    let workers = ai_fixture::all_of(&world, owner, ai_fixture::WORKER).len() as u32;
    let hero = ai_fixture::all_of(&world, owner, ai_fixture::HERO)[0];
    let rows = colonies_with(&world, None);
    let row = rows.iter().find(|r| r.player == 1).unwrap();
    assert_eq!(row.workers, workers);
    assert_eq!(row.units, workers + 1, "the workers and the hero");
    assert_eq!(row.heroes.len(), 1);
    assert_eq!(row.heroes[0].status, HeroStatus::Alive);

    // Fallen heroes stay listed and leave the unit count.
    let state = world.state_mut();
    canopy_sim::heroes::retain(state.entities.get_mut(EntityId(hero)).unwrap());
    let row = colonies_with(&world, None)
        .into_iter()
        .find(|r| r.player == 1)
        .unwrap();
    assert_eq!(row.units, workers);
    assert_eq!(row.heroes[0].status, HeroStatus::Fallen);

    // Queued for revival at a building: reviving.
    let hall = ai_fixture::all_of(&world, owner, ai_fixture::HALL)[0];
    world
        .state_mut()
        .entities
        .get_mut(EntityId(hall))
        .unwrap()
        .revival = Some(RevivalQueue {
        queue: vec![RevivalEntry {
            id: 1,
            hero: EntityId(hero),
            level: 1,
            progress: 0,
        }],
    });
    let row = colonies_with(&world, None)
        .into_iter()
        .find(|r| r.player == 1)
        .unwrap();
    assert_eq!(row.heroes[0].status, HeroStatus::Reviving);
}

#[test]
fn the_mailbox_keeps_the_newest_snapshots_in_order() {
    let mailbox = Mailbox::default();
    let mut out = Vec::new();
    assert_eq!(mailbox.latest(), None);
    assert!(mailbox.take(&mut out) && out.is_empty());
    for tick in 0..10 {
        mailbox.publish(snapshot(tick));
    }
    assert_eq!(mailbox.latest(), Some(9));
    assert!(mailbox.take(&mut out));
    let ticks: Vec<u32> = out.iter().map(|s| s.tick()).collect();
    assert_eq!(ticks, [6, 7, 8, 9]);
}

#[test]
fn a_busy_mailbox_does_not_block_the_reader() {
    let mailbox = Arc::new(Mailbox::default());
    mailbox.publish(snapshot(1));
    let guard = mailbox.ring.lock().unwrap();
    let mut out = vec![snapshot(0)];
    // The writer holds the lock: the reader returns at once and keeps what it had.
    assert!(!mailbox.take(&mut out));
    assert_eq!(out[0].tick(), 0);
    drop(guard);
    assert!(mailbox.take(&mut out));
    assert_eq!(out[0].tick(), 1);
}

#[test]
fn the_handoff_carries_every_tick_across_threads() {
    let mailbox = Arc::new(Mailbox::default());
    let writer = {
        let mailbox = mailbox.clone();
        std::thread::spawn(move || {
            for tick in 0..2000 {
                mailbox.publish(snapshot(tick));
            }
        })
    };
    let mut out = Vec::new();
    let mut last = None;
    while last != Some(1999) {
        if mailbox.take(&mut out) {
            // Whatever the reader sees is in order and consecutive.
            for pair in out.windows(2) {
                assert_eq!(pair[0].tick() + 1, pair[1].tick());
            }
            last = out.last().map(|s| s.tick());
        }
    }
    writer.join().unwrap();
}

#[test]
fn the_render_clock_trails_simulation_time_by_one_tick() {
    let epoch = Instant::now();
    let s = Snapshot {
        presentation: Presentation::default(),
        view: Arc::new(empty_view(0)),
        ai: None,
        held: Arc::default(),
        scene: None,
        colonies: None,
        epoch,
        origin: 100,
        tick_length: TICK,
        cost: TickCost::default(),
        slowdowns: 0,
        decided: false,
        generation: 0,
    };
    let at = |ms: u64| render_tick(&s, epoch + Duration::from_millis(ms));
    assert!((at(250) - 109.0).abs() < 1e-9);
    assert!((at(262) - 109.48).abs() < 1e-9);
    assert_eq!(at(0), 99.0);
}

/// A headless AI-versus-AI match on test-owned content runs on the simulation thread
/// at full speed and every published tick is presented in order.
#[test]
fn a_spectated_ai_match_runs_and_presents_every_tick() {
    use canopy_scene::live::Setup;
    let map = super::ai_fixture::skirmish(vec![], vec![]);
    let setup = super::ai_fixture::setup(true);
    let session = Session::local(setup.clone(), None);
    let world = World::new(super::ai_fixture::content(), &map, setup).unwrap();
    let units = world.state().entities.len();
    let presenter = Presenter::new(
        &world,
        &map,
        None,
        Setup {
            colors: vec![[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            tree_slots: Default::default(),
            doodad_slots: Default::default(),
            statics: 0,
            surface: Default::default(),
        },
    );
    let thread = SimThread::start(
        world,
        session,
        Driver::live(),
        presenter,
        Duration::ZERO,
        100,
        Seat::Observer,
        None,
    );
    let started = Instant::now();
    let mut seen: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    while seen.last().is_none_or(|&t| t < 400) {
        assert!(
            started.elapsed() < Duration::from_secs(120),
            "stalled at {seen:?}"
        );
        assert!(!thread.finished(), "the simulation thread stopped");
        if thread.mailbox().take(&mut out) {
            for s in &out {
                if seen.last().is_none_or(|&t| s.tick() > t) {
                    seen.push(s.tick());
                    assert_eq!(s.presentation.tick, s.tick());
                    assert!(!s.presentation.actors.is_empty());
                    assert!(
                        s.presentation
                            .actors
                            .windows(2)
                            .all(|w| w[0].key < w[1].key)
                    );
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // Fast-forwarded to tick 100 before anything is published, then ticks in order
    // (the reader may miss some between polls, never sees one out of order).
    assert!(seen[0] >= 100, "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0] < w[1]));
    let newest = thread.mailbox().latest().unwrap();
    assert!(newest >= 400);
    assert!(units > 0);
    drop(thread);
}

/// The debug overlay's match speed paces the thread without changing a result, and
/// the shown view (reveal) changes the presentation, not the HUD's view.
#[test]
fn match_speed_paces_ticks_and_reveal_changes_only_the_picture() {
    use canopy_scene::live::Setup;
    let map = super::ai_fixture::skirmish(vec![], vec![]);
    let setup = super::ai_fixture::setup(true);
    let session = Session::local(setup.clone(), None);
    let world = World::new(super::ai_fixture::content(), &map, setup.clone()).unwrap();
    let presenter = Presenter::new(
        &world,
        &map,
        None,
        Setup {
            colors: vec![[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            tree_slots: Default::default(),
            doodad_slots: Default::default(),
            statics: 0,
            surface: Default::default(),
        },
    );
    let thread = SimThread::start(
        world,
        session,
        Driver::live(),
        presenter,
        TICK,
        0,
        Seat::Player(0),
        None,
    );
    thread.control(Control::Speed(4.0));
    thread.control(Control::Shown(Some(Seat::Observer)));
    let started = Instant::now();
    while thread.mailbox().latest().is_none_or(|t| t < 120) {
        assert!(started.elapsed() < Duration::from_secs(20), "stalled");
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut out = Vec::new();
    while !thread.mailbox().take(&mut out) {}
    let newest = out.last().unwrap();
    assert_eq!(newest.tick_length, TICK / 4);
    assert!(newest.presentation.fog.is_none(), "the observer's picture");
    assert!(
        newest.view.fog.is_some(),
        "the player's own view for the HUD"
    );
    // The same ticks as a world stepped on its own.
    let save = thread.save(Duration::from_secs(5)).unwrap();
    drop(thread);
    let mut alone = World::new(super::ai_fixture::content(), &map, setup).unwrap();
    while alone.tick() < save.state.tick {
        alone.step();
    }
    let resumed = World::restore(super::ai_fixture::content(), &map, save).unwrap();
    assert_eq!(resumed.fingerprint(), alone.fingerprint());
}

#[test]
fn outcomes_go_on_the_wire_as_slots() {
    use canopy_content::placement::Owner;
    let outcome = canopy_sim::state::Outcome {
        winner: Some(Owner::Player(2)),
        defeated: vec![Owner::Player(0), Owner::Nobody, Owner::Player(1)],
    };
    let wire = wire_outcome(&outcome);
    assert_eq!(wire.winner, Some(2));
    assert_eq!(wire.defeated, vec![0, 1]);
}
