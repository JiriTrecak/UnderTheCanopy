//! The simulation thread (D3): `canopy_sim::World` steps every 25 ms on its own thread,
//! fed by a `canopy_net::Session` (local for single-player, campaigns and spectating,
//! networked from a lobby, local again under a replay), and each tick is presented
//! (`canopy_scene::live::Presenter`) and published to the render thread.
//!
//! - this module: the snapshot, the mailbox, the render clock and what the two threads
//!   say to each other;
//! - [`runner`]: the loop that steps, presents and publishes, on the thread or stepped
//!   by a developer tool ([`Feed`]);
//! - [`present`]: one tick's presentation, a mission scene's staging and shots;
//! - [`stats`]: the observer panel's rows, read from the whole state.
//!
//! **Schedule.** Tick `n` belongs to simulation time `epoch + n · 25 ms`. The thread
//! computes it one tick early (from `epoch + (n − 1) · 25 ms`), so a tick's cost is hidden
//! from the picture, and never earlier: the match never runs faster than real time. When
//! it falls behind by more than [`MAX_BACKLOG`] ticks it catches up at full speed up to
//! that backlog and moves the epoch for the rest (the match slows down rather than
//! skipping ticks; results do not depend on timing).
//!
//! **Hand-off.** The newest [`RING`] snapshots sit in a ring behind a mutex the
//! simulation holds only to push a pointer; the render thread looks at an atomic tick
//! counter and `try_lock`s, keeping what it has when the lock is busy, so it never waits
//! for the simulation.
//!
//! **Render clock.** The picture shows simulation time minus one tick (D24, Q15):
//! [`render_tick`] from the snapshot's epoch, then two-snapshot interpolation.

mod present;
mod runner;
mod stats;
#[cfg(test)]
mod tests;

pub use present::*;
pub use runner::*;
pub use stats::*;

use canopy_content::placement::Owner;
use canopy_scene::live::Presentation;
use canopy_sim::{World, view::View};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// Length of a simulation tick (D3).
pub const TICK: Duration = Duration::from_millis(25);
/// Ticks the thread computes ahead of their simulation time.
pub const LEAD: u32 = 1;
/// Ticks of backlog the thread catches up at full speed before it moves the schedule.
pub const MAX_BACKLOG: u32 = 8;
/// A networked seat this many committed beats behind catches up (D107: a rejoin, a late
/// spectator, a reconnect): it simulates them as fast as it can, a slice at a time.
const CATCH_UP_BEATS: u32 = 16;
const CATCH_UP_SLICE: Duration = Duration::from_millis(30);
/// Snapshots the render thread can reach.
pub const RING: usize = 4;

/// What one tick cost on the simulation thread, milliseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TickCost {
    pub step: f32,
    pub view: f32,
    pub present: f32,
}

impl TickCost {
    #[cfg(feature = "dev-tools")]
    pub fn total(&self) -> f32 {
        self.step + self.view + self.present
    }
}

/// Whose knowledge the thread presents: a player's (fog, private state of its own
/// entities) or everything (spectators).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seat {
    Observer,
    /// Zero-based player slot.
    Player(u8),
}

impl Seat {
    /// The seat's view of the world as it stands.
    pub fn view(self, world: &World) -> View {
        match self {
            Self::Observer => world.observer_view(),
            Self::Player(slot) => world.view(Owner::Player(slot)),
        }
    }
}

/// Ticks between AI summaries for the debug overlay.
pub const AI_SUMMARY_TICKS: u32 = 10;

/// One presented tick.
#[derive(Debug)]
pub struct Snapshot {
    pub presentation: Presentation,
    /// The seat's view the presentation was made from: the HUD's input.
    pub view: Arc<View>,
    /// What the computer players are doing (debug overlay), when asked for: refreshed
    /// every [`AI_SUMMARY_TICKS`].
    pub ai: Option<Arc<Vec<canopy_sim::ai::Summary>>>,
    /// The seat's own units held inside another entity or waiting to be placed back
    /// (sorted ids, from the view's private flags).
    pub held: Arc<Vec<u32>>,
    /// The mission's camera shot resolved against the map's cameras and the whole state
    /// (old worker `targets`), while one plays.
    pub scene: Option<crate::play::shots::Frames>,
    /// Every player's colony, for the observer panel (observers only; refreshed every
    /// [`AI_SUMMARY_TICKS`]).
    pub colonies: Option<Arc<Vec<ColonyStats>>>,
    /// Simulation time of tick `origin` under the schedule this tick was computed on.
    pub epoch: Instant,
    pub origin: u32,
    /// Real time per tick under this schedule: the tick length over the match speed.
    pub tick_length: Duration,
    pub cost: TickCost,
    /// Times the schedule has moved because the simulation fell behind.
    pub slowdowns: u32,
    /// The match outcome is decided.
    pub decided: bool,
    /// Counts the jumps of the world (replay seeks): a new generation does not follow on
    /// from the snapshots before it.
    pub generation: u32,
}

impl Snapshot {
    pub fn tick(&self) -> u32 {
        self.presentation.tick
    }
}

/// The ring the two threads share.
#[derive(Default)]
pub struct Mailbox {
    ring: Mutex<VecDeque<Arc<Snapshot>>>,
    /// The newest published tick + 1 (0: none yet).
    latest: AtomicU32,
}

impl Mailbox {
    /// Publishes a snapshot (simulation side): holds the lock for a pointer push.
    pub fn publish(&self, snapshot: Arc<Snapshot>) {
        let tick = snapshot.tick();
        {
            let mut ring = self.ring.lock().unwrap_or_else(|e| e.into_inner());
            if ring.len() == RING {
                ring.pop_front();
            }
            ring.push_back(snapshot);
        }
        self.latest.store(tick + 1, Ordering::Release);
    }

    /// The newest published tick, without locking.
    pub fn latest(&self) -> Option<u32> {
        self.latest.load(Ordering::Acquire).checked_sub(1)
    }

    /// Forgets every snapshot (the world jumped: a replay seek).
    pub fn reset(&self) {
        self.ring.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.latest.store(0, Ordering::Release);
    }

    /// Copies the ring into `out` (oldest first) unless the lock is busy; never waits.
    pub fn take(&self, out: &mut Vec<Arc<Snapshot>>) -> bool {
        let Ok(ring) = self.ring.try_lock() else {
            return false;
        };
        out.clear();
        out.extend(ring.iter().cloned());
        true
    }
}

/// The render tick at `now`: simulation time in ticks, one tick behind.
pub fn render_tick(snapshot: &Snapshot, now: Instant) -> f64 {
    let length = snapshot.tick_length.as_secs_f64();
    if length <= 0.0 {
        return f64::from(snapshot.tick());
    }
    let since = if now >= snapshot.epoch {
        (now - snapshot.epoch).as_secs_f64()
    } else {
        -(snapshot.epoch - now).as_secs_f64()
    };
    f64::from(snapshot.origin) + since / length - 1.0
}

/// What the window thread asks of a running match.
pub enum Control {
    /// Holds the match still (single-player; a networked match pauses through the
    /// server: [`Control::Net`]).
    Pause(bool),
    /// A networked match's pause, resume or drop (D107).
    Net(NetControl),
    /// Replies with the world's save between two ticks.
    Save(mpsc::Sender<canopy_sim::Save>),
    /// A chat line (networked matches).
    Chat(String),
    /// Match speed (debug overlay; single player only): simulation ticks per real tick
    /// length. Only the pacing changes, never the results.
    Speed(f32),
    /// Whose view the match presents (debug overlay; single player only): another seat
    /// (an observer reveals the map), or `None` for the seat's own. The HUD and commands
    /// keep the seat's view.
    Shown(Option<Seat>),
    /// Replays: jump to this tick (D60).
    Seek(u32),
    /// Replays: the transport's pause, apart from the game menu's.
    Hold(bool),
    /// Autoplay's speed, or the player taking over.
    Autoplay(AutoplayControl),
}

/// What a networked seat asks of the match server during the match (D107).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetControl {
    Pause,
    Resume,
    /// Drops a seat the match has waited 30 s for.
    Drop(u8),
}

/// What feeds the world its commands: the session (recorded when a recorder is given),
/// or a replay (D60).
pub enum Driver {
    Live {
        recorder: Option<crate::replay::record::Recorder>,
        /// A mission's autoplay plan steering the local player (docs/campaign.md
        /// "Autoplay"): its commands go through the session like the player's own.
        autoplay: Option<AutoplaySpec>,
    },
    Replay(Box<crate::replay::playback::Playback>),
}

impl Driver {
    /// The session alone (tests and the developer tools' shots).
    #[cfg(any(test, feature = "dev-tools"))]
    pub fn live() -> Self {
        Self::Live {
            recorder: None,
            autoplay: None,
        }
    }
}

/// What starts autoplay on the simulation thread (the plan's Lua state lives there).
#[derive(Clone)]
pub struct AutoplaySpec {
    /// The plan (`autoplay.lua`).
    pub source: String,
    pub map: Arc<canopy_content::map::UtcMap>,
}

/// The autoplay speeds the HUD offers (D93): more ticks a second, never longer ticks.
pub const AUTOPLAY_SPEEDS: [f32; 4] = [1.0, 2.0, 4.0, 8.0];
/// Autoplay's starting speed.
pub const AUTOPLAY_SPEED: f32 = 4.0;

/// What the window thread asks of autoplay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AutoplayControl {
    Speed(f32),
    /// The player takes over: the plan stops for good and the match runs at 1×.
    TakeOver,
}

/// Autoplay as of the simulation thread's last loop.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoplayLive {
    /// The plan still plays.
    pub on: bool,
    /// The speed chosen, and the one the match runs at (1× while a cinematic plays).
    pub speed: f32,
    pub running: f32,
    /// The plan's step (`go 300,100`), or why it stopped.
    pub label: String,
    /// Where the camera follows it: its fight, its leading hero or its army (cells).
    pub focus: Option<[f32; 2]>,
}

/// What a replay's transport shows, as of the simulation thread's last loop.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReplayLive {
    pub tick: u32,
    pub start: u32,
    pub end: u32,
    /// How far the background analysis has played the replay (keyframes up to there).
    pub analysed: u32,
    /// The first tick the replay left the recorded match, as far as known.
    pub desync: Option<u32>,
    pub held: bool,
    pub speed: f32,
    /// The tick a seek in progress is heading for.
    pub seeking: Option<u32>,
    /// The latest seek: its target and how long it took, milliseconds.
    pub last_seek: Option<(u32, f32)>,
    pub at_end: bool,
}

/// The match speeds the debug overlay offers (old 1–4×, and half speed).
pub const SPEEDS: [f32; 5] = [0.5, 1.0, 2.0, 3.0, 4.0];
/// A replay's speeds.
pub const REPLAY_SPEEDS: [f32; 5] = [0.5, 1.0, 2.0, 4.0, 8.0];

/// What a running match tells the window thread.
#[derive(Debug, Clone)]
pub enum Notice {
    Net(canopy_net::Event),
    /// The outcome was decided at `tick`.
    Decided {
        outcome: canopy_sim::state::Outcome,
        tick: u32,
    },
}

/// The match's connection and pause state, updated every loop of the thread.
#[derive(Debug, Clone)]
pub struct LiveStatus {
    pub status: canopy_net::Status,
    pub paused: bool,
    pub tick: u32,
    /// A replay's transport (replays only).
    pub replay: Option<ReplayLive>,
    /// Autoplay (matches it plays).
    pub autoplay: Option<AutoplayLive>,
}

/// What a networked seat reports once its world is built (`ready`).
pub struct Ready {
    pub content: canopy_net::ContentIdentity,
    pub build: String,
}

/// The wire form of an outcome: zero-based player slots.
pub fn wire_outcome(outcome: &canopy_sim::state::Outcome) -> canopy_net::wire::WireOutcome {
    canopy_net::wire::WireOutcome {
        winner: outcome.winner.as_ref().and_then(Owner::slot),
        defeated: outcome.defeated.iter().filter_map(Owner::slot).collect(),
    }
}

#[cfg(test)]
#[path = "../../../crates/sim/tests/ai_fixture/mod.rs"]
#[allow(clippy::all)]
pub(crate) mod ai_fixture;

#[cfg(test)]
#[path = "../../../crates/sim/tests/economy_fixture/mod.rs"]
#[allow(clippy::all)]
pub(crate) mod economy_fixture;
