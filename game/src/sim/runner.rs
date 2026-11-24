//! What runs a match: the [`Runner`] steps the world through its session (or a replay),
//! presents every tick for the seat and publishes it into the [`Mailbox`]; the
//! [`SimThread`] runs it on the simulation thread, paced by the schedule (the module
//! header of `sim`), and a [`Feed`] is what the match's frames read from: that thread, or
//! a runner the developer tools step on their own thread.
//!
//! The runner is the one place a snapshot is made ([`Runner::publish`]), so a field added
//! to [`Snapshot`] is filled once.

use super::{
    AI_SUMMARY_TICKS, AUTOPLAY_SPEED, Advanced, AutoplayControl, AutoplayLive, CATCH_UP_BEATS,
    CATCH_UP_SLICE, ColonyStats, Control, Driver, LEAD, LiveStatus, MAX_BACKLOG, Mailbox,
    NetControl, Notice, Ready, ReplayLive, Seat, Snapshot, TickCost, advance_with, colonies_with,
    held_units, present, present_step, scene_targets, wire_outcome,
};
use canopy_net::Session;
use canopy_scene::live::Presenter;
use canopy_sim::World;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// When tick `n` is due: `epoch + (n − origin) · pace`. A speed change moves the origin to
/// the newest tick, so the schedule stays continuous.
struct Schedule {
    epoch: Instant,
    origin: u32,
    /// The real time a tick takes at the match's speed (zero: as fast as it goes).
    pace: Duration,
    /// The tick length at 1×.
    length: Duration,
    /// The speed the schedule runs at: the debug overlay's, or autoplay's.
    running: f32,
    /// Times the schedule moved because the simulation fell behind.
    slowdowns: u32,
    /// When the clock stopped (the menu, the replay transport, a replay's end).
    paused_at: Option<Instant>,
}

/// A mission's autoplay plan steering the local player (docs/campaign.md "Autoplay"): its
/// Lua state lives with the runner, asked after every step; its commands go through the
/// session like the player's own.
struct Autoplay {
    plan: Option<canopy_sim::autoplay::Autoplay>,
    speed: f32,
    label: String,
    focus: Option<[f32; 2]>,
}

/// One match's world, its session and everything that publishes its ticks.
pub struct Runner {
    world: World,
    session: Session,
    driver: Driver,
    presenter: Presenter,
    seat: Seat,
    /// What the picture shows instead of the seat's own view (debug, replay vision).
    shown: Option<Seat>,
    mailbox: Arc<Mailbox>,
    live: Arc<Mutex<LiveStatus>>,
    notices: mpsc::Sender<Notice>,
    want_ai: Arc<AtomicBool>,
    schedule: Schedule,
    /// The debug overlay's speed.
    speed: f32,
    networked: bool,
    menu_pause: bool,
    /// A replay's transport holds the clock.
    hold: bool,
    /// Counts the world's jumps (a replay seek, a catch-up).
    generation: u32,
    last_seek: Option<(u32, f32)>,
    /// The outcome has been told.
    reported: bool,
    autoplay: Option<Autoplay>,
    /// Observers' counts: the replay's own, else kept here.
    tally: crate::replay::tally::Tally,
    colonies: Option<Arc<Vec<ColonyStats>>>,
    ai: Option<Arc<Vec<canopy_sim::ai::Summary>>>,
}

impl Runner {
    /// A runner presenting for `seat`, a tick every `tick_length` (zero: as fast as it is
    /// stepped), publishing into `shared`.
    fn new(
        world: World,
        session: Session,
        mut driver: Driver,
        presenter: Presenter,
        tick_length: Duration,
        seat: Seat,
        shared: Shared,
    ) -> Self {
        let autoplay = match &mut driver {
            Driver::Live { autoplay, .. } => autoplay.take(),
            Driver::Replay(_) => None,
        }
        .map(|spec| Autoplay {
            plan: canopy_sim::autoplay::Autoplay::new(&spec.source, spec.map)
                .inspect_err(|error| tracing::error!(%error, "autoplay plan"))
                .ok(),
            speed: AUTOPLAY_SPEED,
            label: String::new(),
            focus: None,
        });
        let networked = session.room().is_some();
        Self {
            schedule: Schedule {
                epoch: Instant::now(),
                origin: world.tick(),
                pace: tick_length,
                length: tick_length,
                running: 1.0,
                slowdowns: 0,
                paused_at: None,
            },
            world,
            session,
            driver,
            presenter,
            seat,
            shown: None,
            mailbox: shared.mailbox,
            live: shared.live,
            notices: shared.notices,
            want_ai: shared.want_ai,
            speed: 1.0,
            networked,
            menu_pause: false,
            hold: false,
            generation: 0,
            last_seek: None,
            reported: false,
            autoplay,
            tally: Default::default(),
            colonies: None,
            ai: None,
        }
    }

    fn observing(&self) -> bool {
        self.seat == Seat::Observer
    }

    fn replaying(&self) -> bool {
        matches!(self.driver, Driver::Replay(_))
    }

    /// Fast-forwards to `tick`, presenting every tick (a loaded save's start, a late
    /// spectator), unless `stop` is set.
    fn fast_forward(&mut self, tick: u32, stop: &AtomicBool) {
        let started = Instant::now();
        while self.world.tick() < tick && !stop.load(Ordering::Relaxed) {
            if self.advance().is_none() {
                if self.replaying() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        if tick > 0 {
            tracing::info!(
                tick = self.world.tick(),
                ms = started.elapsed().as_millis() as u64,
                "fast-forwarded"
            );
        }
    }

    /// Steps the world once and presents it.
    fn advance(&mut self) -> Option<Advanced> {
        advance_with(
            &mut self.world,
            &mut self.session,
            &mut self.driver,
            &mut self.presenter,
            self.seat,
            self.shown,
        )
    }

    /// The observer panel's rows.
    fn colonies(&self) -> Arc<Vec<ColonyStats>> {
        let tally = match &self.driver {
            Driver::Replay(p) => &p.tally,
            Driver::Live { .. } => &self.tally,
        };
        Arc::new(colonies_with(&self.world, Some(tally)))
    }

    /// Publishes the world as it stands before its first step.
    fn publish_first(&mut self) {
        let (presentation, view) = present(&self.world, &mut self.presenter, self.seat);
        if self.observing() {
            self.colonies = Some(self.colonies());
        }
        self.schedule.epoch = Instant::now();
        self.schedule.origin = self.world.tick();
        self.publish(Advanced {
            held: Arc::new(held_units(&view)),
            scene: scene_targets(&self.world, &view),
            decided: view.outcome.is_some(),
            presentation,
            view,
            cost: TickCost::default(),
        });
    }

    /// Publishes a presented tick: the one place a [`Snapshot`] is made.
    fn publish(&mut self, a: Advanced) {
        self.mailbox.publish(Arc::new(Snapshot {
            presentation: a.presentation,
            view: a.view,
            ai: self.ai.clone(),
            held: a.held,
            scene: a.scene,
            colonies: self.colonies.clone(),
            epoch: self.schedule.epoch,
            origin: self.schedule.origin,
            tick_length: self.schedule.pace,
            cost: a.cost,
            slowdowns: self.schedule.slowdowns,
            decided: a.decided,
            generation: self.generation,
        }));
    }

    /// The world jumped (a replay seek, a catch-up): the picture starts over from it, as
    /// a new generation, its schedule from now.
    fn restart_picture(&mut self) {
        self.presenter.reset();
        self.generation += 1;
        self.mailbox.reset();
        let now = Instant::now();
        let a = present_step(
            &self.world,
            &mut self.presenter,
            self.seat,
            self.shown,
            now,
            now,
        );
        self.schedule.epoch = now;
        self.schedule.origin = self.world.tick();
        if self.observing() {
            self.colonies = Some(self.colonies());
        }
        // The jump's own snapshot carries no AI summary; the next tick's keeps the last.
        let ai = self.ai.take();
        self.publish(a);
        self.ai = ai;
    }

    /// Applies a control from the window thread; a replay's seek is returned to make
    /// once all are read (only the newest counts).
    fn apply(&mut self, control: Control) -> Option<u32> {
        let networked = self.networked;
        let replaying = self.replaying();
        match control {
            Control::Pause(pause) if !networked => self.menu_pause = pause,
            Control::Hold(on) if replaying => self.hold = on,
            Control::Save(reply) => {
                let _ = reply.send(self.world.save());
            }
            Control::Chat(text) => self.session.chat(&text),
            Control::Net(NetControl::Pause) => self.session.pause(),
            Control::Net(NetControl::Resume) => self.session.resume(),
            Control::Net(NetControl::Drop(player)) => self.session.drop_player(player),
            Control::Speed(s) if !networked && s > 0.0 => self.speed = s,
            Control::Shown(seat) if !networked => self.shown = seat,
            Control::Seek(tick) if replaying => return Some(tick),
            Control::Autoplay(AutoplayControl::Speed(s)) if s > 0.0 => {
                if let Some(a) = &mut self.autoplay {
                    a.speed = s;
                }
            }
            Control::Autoplay(AutoplayControl::TakeOver) => {
                if let Some(a) = &mut self.autoplay
                    && a.plan.take().is_some()
                {
                    a.label = "taken over".into();
                    tracing::info!("autoplay: taken over");
                }
            }
            Control::Pause(_)
            | Control::Hold(_)
            | Control::Speed(_)
            | Control::Shown(_)
            | Control::Seek(_)
            | Control::Autoplay(_) => {}
        }
        None
    }

    /// A replay's seek to `target`.
    fn seek(&mut self, target: u32) {
        let Driver::Replay(playback) = &mut self.driver else {
            return;
        };
        if let Ok(mut l) = self.live.lock()
            && let Some(r) = &mut l.replay
        {
            r.seeking = Some(target);
        }
        match playback.seek(&mut self.world, target) {
            Ok(s) => self.last_seek = Some((s.to, s.ms)),
            Err(error) => {
                tracing::error!(error = %format!("{error:#}"), "replay seek failed")
            }
        }
        self.restart_picture();
        if self.schedule.paused_at.is_some() {
            self.schedule.paused_at = Some(self.schedule.epoch);
        }
    }

    /// Whether a replay has played to its end.
    fn at_end(&self) -> bool {
        match &self.driver {
            Driver::Replay(p) => self.world.tick() >= p.end_tick(),
            Driver::Live { .. } => false,
        }
    }

    /// The clock stands while the menu, the transport or a replay's end holds it; it
    /// resumes where it stopped, without catch-up.
    fn hold_clock(&mut self, at_end: bool) {
        let hold = self.menu_pause || self.hold || at_end;
        match (hold, self.schedule.paused_at) {
            (true, None) => self.schedule.paused_at = Some(Instant::now()),
            (false, Some(at)) => {
                self.schedule.epoch += at.elapsed();
                self.schedule.paused_at = None;
            }
            _ => {}
        }
    }

    /// A new pace from the newest tick on, so the schedule stays continuous: the debug
    /// overlay's speed, or autoplay's (1× while a cinematic plays, so it can be watched).
    fn repace(&mut self) {
        let wanted = match &self.autoplay {
            Some(a) if a.plan.is_some() => {
                if canopy_sim::mission::blocks_commands(self.world.state()).is_some() {
                    1.0
                } else {
                    a.speed
                }
            }
            _ => self.speed,
        };
        let s = &mut self.schedule;
        if wanted != s.running && !s.length.is_zero() && !self.networked {
            let now_tick = self.world.tick();
            s.epoch += s.pace * (now_tick - s.origin);
            s.origin = now_tick;
            s.pace = s.length.div_f32(wanted);
            s.running = wanted;
        }
    }

    /// What the window thread polls: the session, the pause, autoplay and a replay's
    /// transport (skipped when the lock is busy).
    fn tell_live(&self, at_end: bool) {
        let Ok(mut l) = self.live.try_lock() else {
            return;
        };
        l.status = self.session.status();
        l.paused = self.schedule.paused_at.is_some();
        l.tick = self.world.tick();
        l.autoplay = self.autoplay.as_ref().map(|a| AutoplayLive {
            on: a.plan.is_some(),
            speed: a.speed,
            running: self.schedule.running,
            label: a.label.clone(),
            focus: a.focus,
        });
        if let Driver::Replay(p) = &self.driver {
            let a = p.analysis();
            let desync = match (p.desync, a.desync) {
                (Some(x), Some(y)) => Some(x.min(y)),
                (x, y) => x.or(y),
            };
            l.replay = Some(ReplayLive {
                tick: self.world.tick(),
                start: p.script.start_tick,
                end: p.end_tick(),
                analysed: if a.done { p.end_tick() } else { a.analysed },
                desync,
                held: self.hold,
                speed: self.speed,
                seeking: None,
                last_seek: self.last_seek,
                at_end,
            });
        }
    }

    /// A networked seat far behind its match runs the committed beats as fast as it can,
    /// unpresented, a slice at a time, then the picture starts over from the newest one.
    /// Whether it caught up a slice.
    fn catch_up(&mut self) -> bool {
        if !self.networked || self.session.behind() <= CATCH_UP_BEATS {
            return false;
        }
        let started = Instant::now();
        while started.elapsed() < CATCH_UP_SLICE && self.session.behind() > CATCH_UP_BEATS / 2 {
            let Some(turn) = self.session.advance(&mut self.world) else {
                break;
            };
            if let Driver::Live {
                recorder: Some(recorder),
                ..
            } = &mut self.driver
            {
                recorder.stepped(&turn.commands, &self.world);
            }
            if self.observing() {
                self.tally.observe(&self.world);
            }
        }
        self.restart_picture();
        true
    }

    /// Steps the world once, lets autoplay answer, keeps the observers' counts, tells the
    /// outcome once and publishes the tick; false while the session waits for its beat
    /// (or a replay has ended).
    fn step(&mut self) -> bool {
        let Some(advanced) = self.advance() else {
            return false;
        };
        if let Some(a) = &mut self.autoplay
            && let Some(plan) = &mut a.plan
        {
            let _span = tracing::trace_span!("autoplay").entered();
            for action in plan.tick(&mut self.world) {
                self.session.send(action);
            }
            for line in plan.drain_lines() {
                tracing::info!(target: "autoplay", "{line}");
            }
            a.label = match plan.status() {
                canopy_sim::autoplay::Status::Failed(e) => format!("stopped: {e}"),
                _ => plan.label().to_string(),
            };
            a.focus = plan.focus(&self.world).map(|(x, z)| [x, z]);
        }
        if self.observing() && !self.replaying() {
            self.tally.observe(&self.world);
        }
        if let (Some(outcome), false) = (&advanced.view.outcome, self.reported) {
            self.reported = true;
            let _ = self.notices.send(Notice::Decided {
                outcome: outcome.clone(),
                tick: self.world.tick(),
            });
            if self.networked {
                self.session.report_outcome(
                    wire_outcome(outcome),
                    self.world.tick(),
                    self.world.fingerprint(),
                );
            }
        }
        let tick = self.world.tick();
        if !self.want_ai.load(Ordering::Relaxed) {
            self.ai = None;
        } else if self.ai.is_none() || tick.is_multiple_of(AI_SUMMARY_TICKS) {
            self.ai = Some(Arc::new(self.world.ai_summaries()));
        }
        if self.observing() && tick.is_multiple_of(AI_SUMMARY_TICKS) {
            self.colonies = Some(self.colonies());
        }
        self.publish(advanced);
        true
    }

    /// Reads the window's controls, making only the newest replay seek.
    fn read_controls(&mut self, controls: &mpsc::Receiver<Control>) {
        let mut seek = None;
        while let Ok(control) = controls.try_recv() {
            seek = self.apply(control).or(seek);
        }
        if let Some(target) = seek {
            self.seek(target);
        }
    }

    /// One turn of the simulation thread: the window's controls, the network's events,
    /// the clock, then the next tick once it is due (sleeping a little until then).
    fn turn(&mut self, controls: &mpsc::Receiver<Control>) {
        self.read_controls(controls);
        for event in self.session.poll() {
            let _ = self.notices.send(Notice::Net(event));
        }
        let at_end = self.at_end();
        self.hold_clock(at_end);
        self.repace();
        self.tell_live(at_end);
        if self.schedule.paused_at.is_some() {
            std::thread::sleep(Duration::from_millis(5));
            return;
        }
        if self.catch_up() {
            return;
        }
        let s = &mut self.schedule;
        let next = self.world.tick() + 1;
        let ahead = (next - s.origin).saturating_sub(LEAD);
        let due = s.epoch + s.pace * ahead;
        let now = Instant::now();
        if now < due {
            std::thread::sleep((due - now).min(Duration::from_millis(5)));
            return;
        }
        if !s.pace.is_zero() {
            let behind = ((now - due).as_secs_f64() / s.pace.as_secs_f64()) as u32;
            if behind > MAX_BACKLOG {
                s.epoch += s.pace * (behind - MAX_BACKLOG);
                s.slowdowns += 1;
            }
        }
        if !self.step() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// What a runner shares with the window thread.
struct Shared {
    mailbox: Arc<Mailbox>,
    live: Arc<Mutex<LiveStatus>>,
    notices: mpsc::Sender<Notice>,
    want_ai: Arc<AtomicBool>,
}

impl Shared {
    fn new(session: &Session, world: &World, driver: &Driver) -> (Self, mpsc::Receiver<Notice>) {
        let (notices, received) = mpsc::channel();
        let shared = Self {
            mailbox: Arc::default(),
            live: Arc::new(Mutex::new(LiveStatus {
                status: session.status(),
                paused: false,
                tick: world.tick(),
                replay: matches!(driver, Driver::Replay(_)).then(ReplayLive::default),
                autoplay: None,
            })),
            notices,
            want_ai: Arc::default(),
        };
        (shared, received)
    }
}

/// A running match on the simulation thread.
pub struct SimThread {
    mailbox: Arc<Mailbox>,
    stop: Arc<AtomicBool>,
    /// The debug overlay wants AI summaries.
    want_ai: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    controls: mpsc::Sender<Control>,
    notices: mpsc::Receiver<Notice>,
    live: Arc<Mutex<LiveStatus>>,
}

impl SimThread {
    /// Starts a match fed by `driver` (the session, recorded when it has a recorder, or a
    /// replay, D60): first fast-forwards to `start_tick` (presenting every tick), then runs
    /// at `tick_length` per tick (zero: as fast as possible), presenting for `seat`. A
    /// networked seat reports `ready` once its world is built, and its outcome to the
    /// server once decided (D32).
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        world: World,
        session: Session,
        driver: Driver,
        presenter: Presenter,
        tick_length: Duration,
        start_tick: u32,
        seat: Seat,
        ready: Option<Ready>,
    ) -> Self {
        let (shared, notices) = Shared::new(&session, &world, &driver);
        let (mailbox, live, want_ai) = (
            shared.mailbox.clone(),
            shared.live.clone(),
            shared.want_ai.clone(),
        );
        let stop = Arc::new(AtomicBool::new(false));
        let (control_tx, controls) = mpsc::channel::<Control>();
        let handle = {
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("simulation".into())
                .spawn(move || {
                    let _span = tracing::info_span!("simulation_thread").entered();
                    // Every frame waits on ticks: keep this off the efficiency cores.
                    canopy_render::priority::raise_current_thread();
                    let mut runner =
                        Runner::new(world, session, driver, presenter, tick_length, seat, shared);
                    if let Some(ready) = ready {
                        let tick = runner.world.tick();
                        runner.session.ready(ready.content, &ready.build, tick);
                    }
                    runner.fast_forward(start_tick, &stop);
                    runner.publish_first();
                    while !stop.load(Ordering::Relaxed) {
                        runner.turn(&controls);
                    }
                })
                .expect("the simulation thread starts")
        };
        Self {
            mailbox,
            stop,
            want_ai,
            handle: Some(handle),
            controls: control_tx,
            notices,
            live,
        }
    }

    /// Sends a control to the simulation thread.
    pub fn control(&self, control: Control) {
        let _ = self.controls.send(control);
    }

    /// What happened since the last call (network events, the decision).
    pub fn notices(&self) -> Vec<Notice> {
        self.notices.try_iter().collect()
    }

    /// The session's status and the pause, as of the thread's last loop.
    pub fn live(&self) -> LiveStatus {
        read(&self.live)
    }

    /// The world's save, taken between ticks (waits for the thread at most `timeout`).
    pub fn save(&self, timeout: Duration) -> Option<canopy_sim::Save> {
        let (tx, rx) = mpsc::channel();
        self.control(Control::Save(tx));
        rx.recv_timeout(timeout).ok()
    }

    pub fn mailbox(&self) -> &Mailbox {
        &self.mailbox
    }

    /// Whether the thread has stopped (it only stops when asked, or by panicking).
    pub fn finished(&self) -> bool {
        self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for SimThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            tracing::error!("the simulation thread panicked");
        }
    }
}

fn read(live: &Mutex<LiveStatus>) -> LiveStatus {
    live.lock()
        .map(|l| l.clone())
        .unwrap_or_else(|e| e.into_inner().clone())
}

/// A runner the developer tools step on their own thread, each tick shown as soon as it
/// is published: what a capture or a scene preview sees is what the game's frames do.
#[cfg(feature = "dev-tools")]
pub struct Stepped {
    runner: Runner,
    controls_tx: mpsc::Sender<Control>,
    controls: mpsc::Receiver<Control>,
    notices: mpsc::Receiver<Notice>,
}

#[cfg(feature = "dev-tools")]
impl Stepped {
    pub fn new(
        world: World,
        session: Session,
        driver: Driver,
        presenter: Presenter,
        seat: Seat,
    ) -> Self {
        let (shared, notices) = Shared::new(&session, &world, &driver);
        let mut runner = Runner::new(
            world,
            session,
            driver,
            presenter,
            Duration::ZERO,
            seat,
            shared,
        );
        runner.publish_first();
        let (controls_tx, controls) = mpsc::channel();
        Self {
            runner,
            controls_tx,
            controls,
            notices,
        }
    }

    /// Simulates one tick, after the controls sent since the last one; false while the
    /// session waits (a local session never does).
    pub fn step(&mut self) -> bool {
        self.runner.read_controls(&self.controls);
        let stepped = self.runner.step();
        self.runner.tell_live(self.runner.at_end());
        stepped
    }

    /// The world it steps (the tools' state edits, the ghost's verdict).
    pub fn world(&self) -> &World {
        &self.runner.world
    }

    pub fn world_mut(&mut self) -> &mut World {
        &mut self.runner.world
    }
}

/// Where a match's frames take their ticks from.
pub enum Feed {
    /// The simulation thread, paced in real time (the game).
    Thread(SimThread),
    /// A runner stepped by a developer tool.
    #[cfg(feature = "dev-tools")]
    Stepped(Box<Stepped>),
}

impl Feed {
    pub fn control(&self, control: Control) {
        match self {
            Self::Thread(t) => t.control(control),
            #[cfg(feature = "dev-tools")]
            Self::Stepped(s) => {
                let _ = s.controls_tx.send(control);
            }
        }
    }

    /// What happened since the last call (network events, the decision).
    pub fn notices(&self) -> Vec<Notice> {
        match self {
            Self::Thread(t) => t.notices(),
            #[cfg(feature = "dev-tools")]
            Self::Stepped(s) => s.notices.try_iter().collect(),
        }
    }

    /// The session's status and the pause.
    pub fn live(&self) -> LiveStatus {
        match self {
            Self::Thread(t) => t.live(),
            #[cfg(feature = "dev-tools")]
            Self::Stepped(s) => read(&s.runner.live),
        }
    }

    /// The world's save between ticks (the thread's within `timeout`).
    pub fn save(&self, timeout: Duration) -> Option<canopy_sim::Save> {
        match self {
            Self::Thread(t) => t.save(timeout),
            #[cfg(feature = "dev-tools")]
            Self::Stepped(s) => Some(s.runner.world.save()),
        }
    }

    pub fn mailbox(&self) -> &Mailbox {
        match self {
            Self::Thread(t) => t.mailbox(),
            #[cfg(feature = "dev-tools")]
            Self::Stepped(s) => &s.runner.mailbox,
        }
    }

    /// Asks for (or stops) AI summaries in the snapshots.
    pub fn want_ai_summaries(&self, on: bool) {
        let want = match self {
            Self::Thread(t) => &t.want_ai,
            #[cfg(feature = "dev-tools")]
            Self::Stepped(s) => &s.runner.want_ai,
        };
        want.store(on, Ordering::Relaxed);
    }

    /// Whether the match has stopped running (the thread only stops when asked, or by
    /// panicking).
    pub fn finished(&self) -> bool {
        match self {
            Self::Thread(t) => t.finished(),
            #[cfg(feature = "dev-tools")]
            Self::Stepped(_) => false,
        }
    }
}
