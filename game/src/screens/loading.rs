//! Loading: the game's data at start (the boot screen), and a match on a worker thread
//! while the loading screen shows its progress; every way a match starts (a new one, a
//! restart, a save, a replay, the development options) goes through here.
//!
//! The worker reads the map, builds (or restores) the world and its session, the static
//! scene and the presenter ([`crate::world::prepare`]); the window thread then uploads
//! the scene to the GPU and starts the simulation thread. Leaving the loading screen
//! drops the job: the worker finishes on its own and its result is discarded.

use super::{
    Ctx, DevStart, Game, Input, campaign,
    flow::{Intent, Origin},
    in_match::{MatchKind, Playing, Start, Watching},
    match_ui::MissionHud,
    play_options, widgets,
};
use crate::play::run::Host;
use crate::saves::{self, MatchIdentity};
use crate::settings::keys;
use crate::sim::Ready;
use crate::{
    data::{BootStage, GameData},
    paths::Paths,
    world::{self, MatchRequest, MatchSpec, Prepared, Stage},
};
use anyhow::Result;
use canopy_render::Gpu;
use canopy_ui::text::escape;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;

/// What to load.
pub enum Job {
    Match(Box<MatchRequest>),
    /// A development view (`--map`, `--spectate` with their options).
    Dev(DevSpec),
}

/// The owned form of [`MatchSpec`] for development views.
#[derive(Debug, Clone)]
pub struct DevSpec {
    pub map: String,
    pub hour: Option<f32>,
    pub players: Option<usize>,
    pub biome: Option<String>,
    /// Another atmosphere for the map (`--atmosphere`, D118).
    pub atmosphere: Option<String>,
    /// Another water profile for the map's water (`--water`, D171).
    pub water: Option<String>,
    pub crowd: Option<u32>,
    pub colors: Option<Vec<usize>>,
    pub races: Option<Vec<String>>,
    /// The local player's slot (`--map`); `None` spectates (`--spectate`).
    pub human: Option<u8>,
    /// Trying an ability with this unit (the editor's encounter).
    pub encounter: Option<String>,
    /// The map's autoplay plan steers the local player (`--autoplay`, the editor's Test
    /// with AI).
    pub autoplay: bool,
}

enum Message {
    Progress(Stage, f32),
    Done(Box<Result<Prepared>>),
}

/// A load in progress.
pub struct LoadJob {
    rx: mpsc::Receiver<Message>,
    pub stage: Stage,
    pub progress: f32,
}

impl LoadJob {
    /// Loads `job` on a worker thread; with `uploader`, the worker uploads the world to
    /// the GPU too, so the window thread only installs it.
    pub fn spawn(
        paths: Paths,
        data: Arc<GameData>,
        job: Job,
        uploader: Option<canopy_render::WorldUploader>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("match-loader".into())
            .spawn(move || {
                let progress_tx = tx.clone();
                let progress = move |stage: Stage, value: f32| {
                    let _ = progress_tx.send(Message::Progress(stage, value));
                };
                let result = match job {
                    Job::Match(request) => world::prepare(&paths, &data, *request, &progress),
                    Job::Dev(spec) => dev(&paths, &data, &spec, &progress),
                };
                let result = result.and_then(|mut prepared| {
                    if let Some(uploader) = uploader {
                        let loaded = &mut prepared.loaded;
                        // The effects the match can reach load beside the world.
                        let effects = loaded.effects.as_ref();
                        let world = std::thread::scope(|scope| {
                            let world = scope.spawn(|| {
                                uploader.build(
                                    &loaded.pack,
                                    &loaded.scene.world,
                                    &loaded.environment,
                                )
                            });
                            if let Some(effects) = effects {
                                let all = effects.graph_programs();
                                let programs: Vec<&str> = effects
                                    .graph_programs_of(&effects.loaded())
                                    .iter()
                                    .map(|&i| all[i as usize])
                                    .collect();
                                uploader.load_effects(
                                    &loaded.pack,
                                    effects.textures(),
                                    effects.wanted_textures(),
                                    &programs,
                                );
                            }
                            world.join().expect("the world uploads")
                        });
                        loaded.upload = Some(world?);
                    }
                    Ok(prepared)
                });
                let _ = tx.send(Message::Done(Box::new(result)));
            })
            .expect("the loader thread starts");
        Self {
            rx,
            stage: Stage::Map,
            progress: 0.0,
        }
    }

    /// The prepared match once the worker is done.
    pub fn poll(&mut self) -> Option<Result<Prepared>> {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Progress(stage, value) => {
                    self.stage = stage;
                    self.progress = value;
                }
                Message::Done(result) => return Some(*result),
            }
        }
        None
    }
}

fn dev(
    paths: &Paths,
    data: &GameData,
    spec: &DevSpec,
    progress: &dyn Fn(Stage, f32),
) -> Result<Prepared> {
    progress(Stage::World, 0.3);
    let (loaded, game) = world::load(
        paths,
        &MatchSpec {
            map: &spec.map,
            hour: spec.hour,
            players: spec.players,
            biome: spec.biome.as_deref(),
            atmosphere: spec.atmosphere.as_deref(),
            weather: None,
            water: spec.water.as_deref(),
            crowd: spec.crowd,
            gallery: false,
            only: None,
            colors: spec.colors.clone(),
            races: spec.races.clone(),
            human: spec.human,
            content: Some(data.content.clone()),
            encounter: spec.encounter.as_deref(),
            exploration: None,
            autoplay: spec.autoplay,
        },
    )?;
    progress(Stage::Gpu, 0.85);
    let entry = data.map(&spec.map);
    let map_identity = entry.and_then(|m| m.identity().ok()).unwrap_or_default();
    Ok(Prepared {
        loaded,
        game,
        map_name: entry.map_or_else(|| spec.map.clone(), |m| m.name.clone()),
        map_identity,
        objectives: Vec::new(),
    })
}

// --- Boot, starting a match, the loading screen ----------------------------------------

/// What the boot thread reports.
enum BootMessage {
    Stage(BootStage, f32),
    Done(Box<Result<GameData>>),
}

/// The game's data loading at start, and what to open once it has.
pub struct Boot {
    rx: Option<mpsc::Receiver<BootMessage>>,
    stage: (BootStage, f32),
    pub error: Option<String>,
    /// The match the development options start once loaded (`--map`, `--spectate`).
    dev: Option<DevStart>,
    /// A replay the command line asks to watch once loaded.
    pub replay: Option<PathBuf>,
}

impl Boot {
    /// Loads the game's data on a thread of its own.
    pub fn start(
        paths: &Paths,
        pack: Arc<canopy_assets::Pack>,
        dev: Option<DevStart>,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let paths = paths.clone();
        std::thread::Builder::new()
            .name("boot".into())
            .spawn(move || {
                let progress_tx = tx.clone();
                let progress = move |stage, value| {
                    let _ = progress_tx.send(BootMessage::Stage(stage, value));
                };
                let result = GameData::load(&paths, pack, &progress);
                let _ = tx.send(BootMessage::Done(Box::new(result)));
            })?;
        Ok(Self {
            rx: Some(rx),
            stage: (BootStage::Pack, 0.0),
            error: None,
            dev,
            replay: None,
        })
    }
}

/// What happens once a load finishes.
#[derive(Debug, Clone)]
pub struct PendingStart {
    pub kind: MatchKind,
    pub me: Option<u8>,
    pub map: String,
    pub networked: bool,
    pub camera: Option<[f32; 4]>,
    /// Control groups of a loaded save.
    pub groups: Option<Vec<Vec<u32>>>,
    pub start_tick: u32,
    /// Palette colours by player number (the lobby's or a replay's), when not their own.
    pub colors: Option<Vec<usize>>,
    /// The replay this load watches.
    pub watching: Option<Watching>,
}

impl PendingStart {
    /// A match from its start, with nothing to restore.
    pub fn new(kind: MatchKind, me: Option<u8>, map: &str) -> Self {
        Self {
            kind,
            me,
            map: map.to_string(),
            networked: false,
            camera: None,
            groups: None,
            start_tick: 0,
            colors: None,
            watching: None,
        }
    }
}

/// A match that can be started again (restart, retry).
#[derive(Debug, Clone)]
pub struct Rerun {
    pub map: String,
    pub setup: canopy_sim::MatchSetup,
    pub me: Option<u8>,
    pub kind: MatchKind,
    pub origin: Origin,
    /// Palette colours by player number, when not their own (skirmish).
    pub colors: Option<Vec<usize>>,
    /// A campaign mission's start (tech, carried heroes, level cap, variables).
    pub campaign: Option<canopy_sim::campaign::CampaignStart>,
    /// The mission's autoplay plan plays it (Play with AI); a restart plays it so again.
    pub autoplay: bool,
}

/// The loading screen's match.
pub struct Loading {
    job: Option<LoadJob>,
    start: PendingStart,
    error: Option<String>,
    started: Instant,
    /// A campaign mission waits on its loading screen once loaded, until the player
    /// clicks or presses a key (docs/campaign.md).
    hold: bool,
    prepared: Option<Prepared>,
}

impl Loading {
    /// Loaded and waiting for the player to begin.
    pub fn ready(&self) -> bool {
        self.prepared.is_some()
    }
}

/// A fresh match seed.
pub fn seed() -> u32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.subsec_nanos() ^ d.as_secs() as u32);
    nanos.max(1)
}

/// The loading screen's actions (`loading.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// A loaded campaign mission begins.
    Begin,
    Back,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "loading.begin" => Self::Begin,
            "loading.back" => Self::Back,
            _ => return None,
        })
    }
}

impl Game {
    pub(super) fn loading_act(&mut self, act: Act, input: &Input<'_>) {
        if !input.clicked {
            return;
        }
        match act {
            Act::Begin => {
                if self.loading.as_ref().is_some_and(Loading::ready) {
                    self.begin_loaded();
                }
            }
            Act::Back => {
                let failed = self.loading.as_ref().is_some_and(|l| l.error.is_some());
                self.apply(if failed {
                    Intent::LoadFailed
                } else {
                    Intent::Back
                });
            }
        }
    }

    /// Loads a match on a worker thread behind the loading screen.
    pub(super) fn start_loading(&mut self, job: Job, start: PendingStart, origin: Origin) {
        let Some(data) = self.data.clone() else {
            return;
        };
        // A match already running ends first (load or restart from its menu).
        if self.playing.is_some() {
            self.end_match();
        }
        self.dialog = None;
        // Autoplay begins at once: it is for watching a mission play, fast.
        let hold = start.kind == MatchKind::Campaign
            && self.campaign.play.as_ref().is_some_and(|p| {
                !p.autoplay
                    || !self
                        .data
                        .as_ref()
                        .is_some_and(|d| d.map(&start.map).is_some_and(|m| m.autoplay))
            });
        self.loading = Some(Loading {
            job: Some(LoadJob::spawn(
                self.paths.clone(),
                data,
                job,
                self.uploader.clone(),
            )),
            start,
            error: None,
            started: Instant::now(),
            hold,
            prepared: None,
        });
        self.apply(Intent::StartMatch(origin));
    }

    /// Starts `rerun`, which a restart or a retry plays again.
    pub(super) fn start_rerun(&mut self, rerun: Rerun) {
        let start = PendingStart {
            colors: rerun.colors.clone(),
            ..PendingStart::new(rerun.kind, rerun.me, &rerun.map)
        };
        // A restart plays the same scenario again: map, players, teams and seed; new
        // matches bring their own seed.
        let setup = rerun.setup.clone();
        let job = Job::Match(Box::new(MatchRequest {
            map: rerun.map.clone(),
            setup: setup.clone(),
            me: rerun.me,
            resume: None,
            session: None,
            colors: rerun.colors.clone(),
            replay: None,
            map_path: None,
            campaign: rerun.campaign.clone(),
            autoplay: rerun.autoplay,
        }));
        self.match_menu.last = Some(Rerun {
            setup,
            ..rerun.clone()
        });
        self.start_loading(job, start, rerun.origin);
    }

    /// The loaded mission begins (a click or a key on its loading screen).
    pub(super) fn begin_loaded(&mut self) {
        if let Some(loading) = &mut self.loading {
            loading.hold = false;
        }
    }

    /// A match from the development options or the editor's Test in game.
    pub(super) fn start_dev(&mut self, dev: DevStart) {
        // Autoplay plays a campaign's mission as its step: its tech, level cap and HUD.
        if dev.spec.autoplay
            && dev.spec.human.is_some()
            && let Some((campaign, step)) = self.mission_step(&dev.spec.map)
        {
            self.campaign.autoplay = true;
            self.run_step(&campaign, step, false);
            return;
        }
        let start = PendingStart {
            camera: dev.camera,
            start_tick: dev.tick,
            colors: dev.spec.colors.clone(),
            ..PendingStart::new(MatchKind::Skirmish, dev.spec.human, &dev.spec.map)
        };
        self.start_loading(Job::Dev(dev.spec), start, Origin::MainMenu);
    }

    /// A loaded match starts (once a held campaign mission is begun); a failed load
    /// shows its error.
    pub(super) fn finish_loading(&mut self, ctx: &mut Ctx<'_>) {
        let Some(prepared) = self.take_loaded() else {
            return;
        };
        let (Some(loading), Some(data)) = (&self.loading, self.data.clone()) else {
            return;
        };
        let (start, loading_started) = (loading.start.clone(), loading.started);
        let identity = data.map(&start.map).map_or_else(
            || MatchIdentity {
                map_id: start.map.clone(),
                map_digest: saves::digest(&prepared.map_identity),
                content_digest: data.content_digest.clone(),
            },
            |m| data.match_identity(m, &prepared.map_identity),
        );
        let ready = start.networked.then(|| Ready {
            content: data.network_identity(&prepared.map_identity),
            build: canopy_net::wire::BUILD.into(),
        });
        let info = self.replay_info(&data, &start, &prepared, &identity);
        self.match_menu.mission_hud = MissionHud::new(prepared.objectives.clone());
        let mut host = Host {
            window: ctx.window,
            gpu: ctx.gpu,
            renderer: ctx.renderer,
            ui: &mut self.host.ui,
            audio: &mut self.audio,
            size: ctx.size,
            scale: ctx.scale,
        };
        let started = Playing::start(
            prepared,
            Start {
                me: start.me,
                kind: start.kind,
                map_id: start.map.clone(),
                identity,
                start_tick: start.start_tick,
                ready,
                camera: start.camera,
                groups: start.groups.clone(),
                name: self.settings.display_name(),
                info,
                watching: start.watching.clone(),
            },
            &mut host,
            &self.play_options,
        );
        match started {
            Ok(playing) => {
                tracing::info!(
                    map = %start.map,
                    ms = loading_started.elapsed().as_millis() as u64,
                    "match started"
                );
                self.playing = Some(playing);
                self.match_menu.surrendered = false;
                self.match_menu.replay_saved = None;
                if start.watching.is_some() {
                    self.replay_ui.reset();
                }
                self.apply(Intent::Loaded);
                self.apply_hud();
            }
            Err(error) => {
                if let Some(loading) = &mut self.loading {
                    loading.error = Some(format!("{error:#}"));
                }
            }
        }
    }

    /// The prepared match once its job is done and nothing holds it.
    fn take_loaded(&mut self) -> Option<Prepared> {
        let loading = self.loading.as_mut()?;
        if let Some(job) = &mut loading.job {
            let result = job.poll()?;
            loading.job = None;
            match result {
                Ok(p) => loading.prepared = Some(p),
                Err(error) => {
                    tracing::error!(error = %format!("{error:#}"), "match failed to load");
                    loading.error = Some(format!("{error:#}"));
                    return None;
                }
            }
        }
        // A campaign mission waits for the player on its loading screen.
        if loading.hold {
            return None;
        }
        loading.prepared.take()
    }

    /// What a replay of this match says about it; matches of the editor's content (Test
    /// in game) and replays themselves are not recorded.
    fn replay_info(
        &self,
        data: &GameData,
        start: &PendingStart,
        prepared: &Prepared,
        identity: &MatchIdentity,
    ) -> Option<crate::replay::MatchInfo> {
        start
            .kind
            .replay_mode()
            .filter(|_| self.testing.is_none() && start.watching.is_none())
            .map(|mode| {
                let setup = prepared.game.world.setup();
                let map_package = data
                    .map(&start.map)
                    .filter(|m| !m.file.path.starts_with(&self.paths.data))
                    .map(|m| m.file.path.clone());
                crate::replay::MatchInfo {
                    mode,
                    map_name: prepared.map_name.clone(),
                    identity: identity.clone(),
                    map_package,
                    players: setup
                        .slots
                        .iter()
                        .map(|s| crate::replay::format::Player {
                            slot: s.player,
                            name: match s.kind {
                                canopy_sim::SlotKind::Ai => {
                                    tr!("menu.computer", number = s.player + 1)
                                }
                                canopy_sim::SlotKind::Human => s
                                    .name
                                    .clone()
                                    .unwrap_or_else(|| tr!("hud.player", number = s.player + 1)),
                            },
                            computer: s.kind == canopy_sim::SlotKind::Ai,
                            race: s.race.clone(),
                            hero: s.hero.clone(),
                            team: s.team,
                            color: start
                                .colors
                                .as_ref()
                                .and_then(|c| c.get(usize::from(s.player)).copied())
                                .unwrap_or(usize::from(s.player)),
                        })
                        .collect(),
                    recorder: start.me,
                    colors: start.colors.clone(),
                }
            })
    }

    /// Takes in the game's data once it has loaded (also while the editor has the window,
    /// so Test in game works when the game opened straight into it).
    pub fn poll_boot(&mut self) {
        let Some(rx) = &self.boot.rx else {
            return;
        };
        let mut done = None;
        while let Ok(message) = rx.try_recv() {
            match message {
                BootMessage::Stage(stage, value) => self.boot.stage = (stage, value),
                BootMessage::Done(result) => done = Some(*result),
            }
        }
        match done {
            Some(Ok(data)) => {
                self.boot.rx = None;
                // The content's command shortcuts join the rebindable catalogue.
                self.catalog = keys::full_catalog(Some(&data.content));
                self.play_options = play_options(&self.settings, &self.catalog);
                self.data = Some(Arc::new(data));
                self.apply(Intent::Booted);
                if let Some(dev) = self.boot.dev.take() {
                    self.start_dev(dev);
                } else if let Some(path) = self.boot.replay.take() {
                    self.watch_replay(&path, None);
                }
            }
            Some(Err(error)) => {
                self.boot.rx = None;
                tracing::error!(error = %format!("{error:#}"), "cannot load the game's data");
                self.boot.error = Some(format!("{error:#}"));
            }
            None => {}
        }
    }

    /// The boot screen: the art, the stage loading and its progress, or the error.
    pub(super) fn show_boot(&mut self) {
        let ui = &mut self.host.ui;
        widgets::visible(ui, "loading/mission-view", false);
        widgets::visible(ui, "loading/art-view", true);
        widgets::visible(ui, "loading/panel-view", false);
        widgets::visible(ui, "loading/art-view/copy", true);
        widgets::visible(ui, "loading/art-view/copy/crest", false);
        widgets::text(ui, "loading/art-view/copy/chapter", "");
        widgets::text(ui, "loading/art-view/copy/title", "Under the Canopy");
        widgets::text(ui, "loading/art-view/copy/briefing", "");
        widgets::visible(ui, "loading/art-view/back", false);
        widgets::text(ui, "loading/art-view/tip", "");
        match &self.boot.error {
            Some(error) => {
                widgets::visible(ui, "loading/art-view/error", true);
                widgets::text(
                    ui,
                    "loading/art-view/error",
                    &tr!("menu.game-could-not-start", error = &escape(error)),
                );
                widgets::text(ui, "loading/art-view/stage", "");
            }
            None => {
                widgets::visible(ui, "loading/art-view/error", false);
                widgets::text(ui, "loading/art-view/stage", &self.boot.stage.0.label());
                if let Some(bar) = ui.find("loading/art-view/progress") {
                    ui.set_value(bar, self.boot.stage.1);
                }
            }
        }
    }

    /// The loading screen: a campaign mission's art and story, else the plain panel.
    pub(super) fn show_loading(&mut self, gpu: &Gpu) {
        let Some(loading) = &self.loading else {
            return;
        };
        let data = self.data.clone();
        let (stage, progress, error) = (
            loading.job.as_ref().map(|j| (j.stage, j.progress)),
            loading.job.as_ref().map_or(1.0, |j| j.progress),
            loading.error.clone(),
        );
        // A campaign mission loads over its art with its story (option A, docs/campaign.md).
        let mission = self
            .campaign
            .play
            .clone()
            .filter(|_| loading.start.kind == MatchKind::Campaign);
        if let (Some(play), Some(data)) = (mission, &data)
            && let Some(c) = data.campaign(&play.campaign)
        {
            let state = campaign::Loading {
                progress,
                ready: loading.prepared.is_some(),
                error: error.as_deref(),
                time: loading.started.elapsed().as_secs_f32(),
            };
            campaign::show_loading(&mut self.host, gpu, data, c, play.step, &state);
            let ui = &mut self.host.ui;
            widgets::visible(ui, "loading/mission-view", true);
            widgets::visible(ui, "loading/art-view", false);
            widgets::visible(ui, "loading/panel-view", false);
            return;
        }
        let ui = &mut self.host.ui;
        // Other matches show the old plain panel.
        widgets::visible(ui, "loading/mission-view", false);
        widgets::visible(ui, "loading/art-view", false);
        widgets::visible(ui, "loading/panel-view", true);
        let label = stage.map_or_else(|| tr!("loading.starting-match"), |(s, _)| s.label());
        widgets::text(
            ui,
            "loading/panel-view/title",
            &if error.is_some() {
                tr!("loading.battlefield-failed")
            } else {
                tr!("loading.preparing")
            },
        );
        widgets::text(
            ui,
            "loading/panel-view/stage",
            if error.is_some() { "" } else { &label },
        );
        widgets::visible(ui, "loading/panel-view/progress", error.is_none());
        if let Some(bar) = ui.find("loading/panel-view/progress") {
            ui.set_value(bar, progress);
        }
        widgets::text(
            ui,
            "loading/panel-view/detail",
            &error
                .as_deref()
                .map_or_else(|| tr!("loading.starts-when-ready"), escape),
        );
        match error {
            Some(error) => {
                widgets::visible(ui, "loading/art-view/error", true);
                widgets::text(
                    ui,
                    "loading/art-view/error",
                    &tr!("loading.battlefield-failed-detail", error = &escape(&error)),
                );
                widgets::text(ui, "loading/art-view/stage", "");
            }
            None => {
                widgets::visible(ui, "loading/art-view/error", false);
                widgets::text(ui, "loading/art-view/stage", &label);
                if let Some(bar) = ui.find("loading/art-view/progress") {
                    ui.set_value(bar, progress);
                }
            }
        }
    }
}
