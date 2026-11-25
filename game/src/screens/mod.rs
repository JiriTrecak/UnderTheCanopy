//! The game's screens and app flow: boot, main menu, campaign, skirmish, multiplayer,
//! replays, loading, the match with its menu and result, settings, saves and feedback.
//!
//! [`Game`] owns the one UI ([`ui_host::UiHost`]: menus, overlays and the in-match HUD),
//! the audio, the flow state machine ([`flow::Flow`]), the models of every screen and the
//! running match ([`in_match::Playing`], the play module's `InMatch`). The window
//! (`app.rs`) forwards events to [`Game::window_event`], calls [`Game::update`] once per
//! frame and [`Game::render`] to draw. Layouts live in `config/ui/layouts/` (one document
//! per screen).
//!
//! Each screen's module holds its model, its actions (`Act`, parsed once from the layout's
//! action name) and the game's handler and `show` for it; this module only routes: input,
//! the flow's transitions, the frame, actions by their prefix ([`Named`]) and what shows.
//! The match itself (orders, the HUD, the camera) is the play module's, not the screens'.

pub mod campaign;
#[cfg(feature = "dev-tools")]
pub mod capture;
mod dialog;
pub mod feedback;
pub mod flow;
pub mod in_match;
pub mod loading;
mod match_menu;
pub mod match_ui;
pub mod menu;
pub mod multiplayer;
#[cfg(test)]
mod net_tests;
pub mod releases;
pub mod replay_ui;
pub mod replays;
mod saves;
pub mod settings_ui;
pub mod skirmish;
mod sounds;
pub mod ui_host;
pub mod widgets;

use crate::play::{keys::Keymap, run::Host, run::Options as PlayOptions};
use crate::{
    data::GameData,
    paths::Paths,
    settings::{Chord, Settings, keys},
    update::Updater,
};
use anyhow::Result;
use canopy_render::{Gpu, Renderer};
use canopy_ui::{Action, ActionKind};
use flow::{Effect, Flow, Intent, Overlay, Screen};
use in_match::Playing;
use loading::DevSpec;
use match_menu::MatchMenu;
use match_ui::MenuPage;
use multiplayer::Multiplayer;
use settings_ui::{Changed, SettingsUi};
use skirmish::Skirmish;
use std::sync::Arc;
use std::time::Instant;
use ui_host::UiHost;
use widgets::Palette;
use winit::{event::WindowEvent, keyboard::ModifiersState, window::Window};

/// Fade-out and fade-in of a screen change, seconds.
const FADE_OUT: f32 = 0.18;
const FADE_IN: f32 = 0.30;

/// What the window gives a frame.
pub struct Ctx<'a> {
    pub gpu: &'a Gpu,
    pub renderer: &'a mut Renderer,
    pub window: Option<&'a Window>,
    /// Target size in physical pixels and the display scale.
    pub size: [u32; 2],
    pub scale: f32,
}

/// What the game asks of the window after a frame.
#[derive(Debug, Default)]
pub struct Requests {
    pub exit: bool,
    /// Open the editor (the main menu's Editor entry).
    pub editor: bool,
    pub vsync: Option<bool>,
}

/// A match started from the development options (`--map`, `--spectate`).
#[derive(Debug, Clone)]
pub struct DevStart {
    pub spec: DevSpec,
    pub tick: u32,
    pub camera: Option<[f32; 4]>,
}

/// A named UI action of the screens, routed by its prefix to the screen that has it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Named {
    Menu(menu::Act),
    Settings(settings_ui::Act),
    Feedback(feedback::Act),
    Releases(releases::Act),
    Campaign(campaign::Act),
    Skirmish(skirmish::Act),
    Replays(replays::Act),
    Viewer(replay_ui::Act),
    Multiplayer(multiplayer::Act),
    Loading(loading::Act),
    Match(match_menu::Act),
    Saves(saves::Act),
    Dialog(dialog::Act),
}

impl Named {
    fn parse(name: &str) -> Option<Self> {
        let (prefix, _) = name.split_once('.')?;
        match prefix {
            "menu" => menu::Act::parse(name).map(Self::Menu),
            "settings" => settings_ui::Act::parse(name).map(Self::Settings),
            "fb" => feedback::Act::parse(name).map(Self::Feedback),
            "releases" => releases::Act::parse(name).map(Self::Releases),
            "campaign" | "steps" | "card" => campaign::Act::parse(name).map(Self::Campaign),
            "skirmish" => skirmish::Act::parse(name).map(Self::Skirmish),
            "replays" => replays::Act::parse(name).map(Self::Replays),
            "replay" => replay_ui::Act::parse(name).map(Self::Viewer),
            "mp" | "lobby" => multiplayer::Act::parse(name).map(Self::Multiplayer),
            "loading" => loading::Act::parse(name).map(Self::Loading),
            "gm" | "overlay" | "result" | "mission" | "autoplay" => {
                match_menu::Act::parse(name).map(Self::Match)
            }
            "saves" => saves::Act::parse(name).map(Self::Saves),
            "dialog" => dialog::Act::parse(name).map(Self::Dialog),
            _ => None,
        }
    }
}

/// What a UI action carries besides its name, read once for the screen that handles it.
pub(crate) struct Input<'a> {
    pub action: &'a Action,
    /// A click or the control's hotkey.
    pub clicked: bool,
    /// A dropdown's chosen option.
    pub selected: Option<usize>,
    /// The row of a repeated list the control is in.
    pub index: Option<usize>,
}

impl<'a> Input<'a> {
    fn of(action: &'a Action) -> Self {
        Self {
            action,
            clicked: matches!(
                action.kind,
                ActionKind::Click { .. } | ActionKind::Hotkey { .. }
            ),
            selected: match action.kind {
                ActionKind::Selected(i) => Some(i),
                _ => None,
            },
            index: action.index,
        }
    }

    /// The control's path (`multiplayer/maps/2`).
    pub fn path(&self) -> &'a str {
        self.action.path.as_deref().unwrap_or("")
    }

    /// A double click.
    pub fn double(&self) -> bool {
        matches!(self.action.kind, ActionKind::Click { count: 2, .. })
    }
}

pub struct Game {
    paths: Paths,
    pub settings: Settings,
    /// The settings changed since they were last written.
    settings_dirty: bool,
    /// Every rebindable shortcut (with the content's command shortcuts once loaded).
    catalog: Vec<keys::Entry>,
    flow: Flow,
    pub host: UiHost,
    palette: Palette,
    data: Option<Arc<GameData>>,
    boot: loading::Boot,
    /// Uploads a match's world on its loader thread (the renderer's, from the first frame).
    uploader: Option<canopy_render::WorldUploader>,
    loading: Option<loading::Loading>,
    pub playing: Option<Playing>,
    /// The game menu, the result and what the screens keep around the running match.
    match_menu: MatchMenu,
    /// The match's draw list: the UI's with the match's decorations (kept between frames).
    decorated: canopy_ui::DrawList,
    campaign: campaign::Run,
    skirmish: Skirmish,
    mp: Multiplayer,
    /// The replays folder and screen, and the viewer's controls (D60).
    replays: replays::Replays,
    replay_ui: replay_ui::ReplayUi,
    saves: saves::Saves,
    settings_ui: SettingsUi,
    dialog: Option<dialog::Dialog>,
    /// The feedback form, its screenshot and the reports going out (D59).
    feedback: feedback::Feedback,
    /// Desktop updates (D43): checked when the main menu comes up.
    updater: Updater,
    /// What's new and the update details.
    releases: releases::Releases,
    /// The one audio output: interface, music and the match's effect sounds.
    pub audio: canopy_audio::Audio,
    /// The game's sound events (the base's and every campaign's) are bound (D97).
    sounds_bound: bool,
    /// What the match follows of the settings (shortcuts, health bars).
    play_options: PlayOptions,
    /// The cursor last set on the window.
    cursor: Option<winit::window::CursorIcon>,
    /// The screen change waiting for the fade-out.
    pending: Option<Intent>,
    fade: f32,
    fading_out: bool,
    /// The window's width in logical pixels (the compact HUD's dock scale).
    hud_width: f32,
    modifiers: ModifiersState,
    started: Instant,
    last_frame: Instant,
    last_reload: Instant,
    requests: Requests,
    view: [f32; 2],
    apply_all: bool,
    clear_actors: bool,
    /// Test in game: the game's own data while a match plays the editor's.
    testing: Option<Arc<GameData>>,
    /// The test match was given up from its game menu: back to the editor at once,
    /// wherever the match would have returned to.
    to_editor: bool,
}

impl Game {
    /// Builds the UI and starts loading the game's data in the background.
    pub fn new(paths: Paths, settings: Settings, gpu: &Gpu, dev: Option<DevStart>) -> Result<Self> {
        let pack = GameData::open_pack(&paths.data)?;
        crate::text::install(crate::text::load(
            &paths.data,
            canopy_content::text::SOURCE_LANGUAGE,
        ));
        let host = UiHost::new(&paths, gpu, &pack)?;
        let boot = loading::Boot::start(&paths, pack, dev)?;
        let audio = canopy_audio::Audio::new(settings.audio);
        let catalog = keys::catalog();
        let play_options = play_options(&settings, &catalog);
        let now = Instant::now();
        // One network thread for the update feed, downloads and the release gallery.
        let http = crate::update::http::Http::new().map(Arc::new);
        if let Err(error) = &http {
            tracing::warn!(%error, "the updater's network thread did not start");
        }
        let releases = releases::Releases::new(&paths.data, http.clone().ok());
        let updater = Updater::new(Box::new(crate::update::remote::Remote::new(
            crate::update::history::installed(),
            paths.update_cache(),
            http,
        )));
        let mut game = Self {
            updater,
            releases,
            palette: Palette::load(&paths),
            saves: saves::Saves::new(&paths.saves()),
            replays: replays::Replays::new(&paths.replays),
            replay_ui: replay_ui::ReplayUi::default(),
            feedback: feedback::Feedback::new(&paths.user),
            campaign: campaign::Run::default(),
            catalog,
            play_options,
            cursor: None,
            hud_width: 0.0,
            settings,
            settings_dirty: false,
            flow: Flow::default(),
            host,
            data: None,
            boot,
            uploader: None,
            skirmish: Skirmish::default(),
            decorated: canopy_ui::DrawList::default(),
            mp: Multiplayer::default(),
            loading: None,
            playing: None,
            match_menu: MatchMenu::default(),
            settings_ui: SettingsUi::default(),
            dialog: None,
            pending: None,
            fade: 1.0,
            fading_out: false,
            audio,
            sounds_bound: false,
            modifiers: ModifiersState::empty(),
            started: now,
            last_frame: now,
            last_reload: now,
            requests: Requests::default(),
            view: [1.0, 1.0],
            apply_all: true,
            clear_actors: false,
            testing: None,
            to_editor: false,
            paths,
        };
        // The editor edits the repository; installed games show its entry disabled.
        if game.paths.repository().is_none()
            && let Some(entry) = game.host.ui.find("main-menu/editor")
        {
            game.host.ui.set_enabled(entry, false);
        }
        Ok(game)
    }

    /// Watches the replay at `path` once the game has loaded (`canopy replay <file>`).
    pub fn watch_on_boot(&mut self, path: std::path::PathBuf) {
        self.boot.replay = Some(path);
    }

    /// Updates never reach the network (benchmarks, captures).
    #[cfg(feature = "dev-tools")]
    pub fn offline_updates(&mut self) {
        self.updater = crate::update::Updater::new(Box::new(crate::update::remote::Offline));
        self.releases.gallery.offline = true;
    }

    /// Test in game (docs/editor.md): a skirmish against computer players on `map` (the
    /// last map played, or the first skirmish map) with `content` in place of the game's
    /// own until the match is left; with `encounter`, that unit tries its abilities near
    /// the player's start instead (no computer players).
    pub fn test_in_game(
        &mut self,
        content: Arc<canopy_content::Content>,
        map: Option<String>,
        map_package: Option<std::path::PathBuf>,
        encounter: Option<String>,
        autoplay: bool,
    ) -> Result<(), String> {
        let data = self.data.clone().ok_or("the game is still loading")?;
        let mut testing = data.testing(content);
        // A map with unsaved edits plays from the editor's copy of its package.
        if let (Some(id), Some(path)) = (&map, map_package) {
            testing.add_test_map(id, path).map_err(|e| e.to_string())?;
        }
        // Chosen here, the map must play on the editor's data alone: one with game data
        // of its own (D198) would miss it.
        let on_base = |id: &str| data.map(id).is_some_and(|m| data.plays_on_base(m));
        let map = map
            .filter(|m| testing.map(m).is_some_and(|e| e.playable))
            .or_else(|| {
                let last = self.match_menu.last.as_ref().map(|r| r.map.clone());
                last.filter(|m| on_base(m))
            })
            .or_else(|| {
                data.playable_maps()
                    .find(|m| data.plays_on_base(m))
                    .map(|m| m.id().to_string())
            })
            .ok_or("no playable map")?;
        self.testing = Some(data.clone());
        self.data = Some(Arc::new(testing));
        self.start_dev(DevStart {
            spec: DevSpec {
                map,
                hour: None,
                players: Some(2),
                biome: None,
                atmosphere: None,
                water: None,
                crowd: None,
                colors: None,
                races: None,
                human: Some(0),
                encounter,
                autoplay,
            },
            tick: 0,
            camera: None,
        });
        Ok(())
    }

    /// Test in game from the editor at a campaign's step (Play from here): the campaign
    /// package at `package` (the editor's copy, unsaved edits included) stands in for its
    /// campaign and step `step` plays as a replay does, back to the campaign screen after.
    pub fn test_campaign(
        &mut self,
        content: Arc<canopy_content::Content>,
        package: &std::path::Path,
        step: usize,
    ) -> Result<(), String> {
        let data = self.data.clone().ok_or("the game is still loading")?;
        let mut testing = data.testing(content);
        let id = testing
            .add_test_campaign(package)
            .map_err(|e| e.to_string())?;
        if testing
            .campaign(&id)
            .is_none_or(|c| step >= c.campaign.steps.len())
        {
            return Err(format!("the campaign {id} has no step {step}"));
        }
        self.testing = Some(data.clone());
        self.data = Some(Arc::new(testing));
        self.run_step(&id, step, false);
        Ok(())
    }

    /// The test match was left: the game's own data is back. True once, when it happens.
    pub fn test_finished(&mut self) -> bool {
        let given_up = self.to_editor && !self.flow.in_match();
        if self.testing.is_none() || !(given_up || matches!(self.flow.screen(), Screen::MainMenu)) {
            return false;
        }
        self.to_editor = false;
        self.data = self.testing.take();
        true
    }

    /// The window's cursor changed behind the game's back (the editor): set it again.
    pub fn forget_cursor(&mut self) {
        self.cursor = None;
    }

    /// Whether the game is ready for the menus (data loaded).
    pub fn booted(&self) -> bool {
        self.data.is_some()
    }

    /// Starts a skirmish on battlefield `map` (its index in the list) with the human in
    /// the first seat and computers in the rest, as the skirmish screen would: for
    /// benchmarks of the match as the window plays it. False before boot.
    #[cfg(feature = "dev-tools")]
    pub fn start_benchmark_skirmish(&mut self, map: usize) -> bool {
        let Some(data) = self.data.clone() else {
            return false;
        };
        self.apply(Intent::Open(Screen::Skirmish));
        self.skirmish.choose_map(&data, map);
        self.skirmish.set_human(0, true);
        for slot in &mut self.skirmish.slots {
            slot.team = None;
        }
        self.start_skirmish();
        true
    }

    /// Whether a match is on screen.
    #[cfg(feature = "dev-tools")]
    pub fn in_match(&self) -> bool {
        self.flow.in_match()
    }

    // --- Input ---------------------------------------------------------------------

    /// A window event: the UI first, then the match.
    pub fn window_event(&mut self, window: Option<&Window>, event: &WindowEvent) {
        match event {
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Focused(focused) => self.audio.set_background(!focused),
            WindowEvent::Occluded(hidden) => self.audio.set_background(*hidden),
            _ => {}
        }
        // A shortcut being rebound takes the next key.
        if self.settings_ui.capturing.is_some()
            && let WindowEvent::KeyboardInput { event: key, .. } = event
            && key.state == winit::event::ElementState::Pressed
            && !key.repeat
        {
            let chord = match key.physical_key {
                winit::keyboard::PhysicalKey::Code(code) => Chord::of(code, self.modifiers),
                _ => None,
            };
            if self
                .settings_ui
                .capture(&mut self.settings, &self.catalog, chord)
            {
                self.settings_dirty = true;
            }
            return;
        }
        let mut consumed = false;
        for e in canopy_ui::winit::translate(event) {
            consumed |= self.host.ui.input(&e);
        }
        if self.fading_out {
            return;
        }
        if let (Some(playing), true) = (&mut self.playing, self.flow.in_match()) {
            if self.flow.overlays().is_empty() {
                // A replay's keys: Space plays and pauses, the arrows skip 10 s.
                if playing.watching.is_some()
                    && !consumed
                    && !self.host.ui.wants_keyboard()
                    && let WindowEvent::KeyboardInput { event: key, .. } = event
                    && let winit::keyboard::PhysicalKey::Code(code) = key.physical_key
                {
                    use winit::keyboard::KeyCode;
                    let skip = replay_ui::SKIP_TICKS as i64;
                    let handled = matches!(
                        code,
                        KeyCode::Space | KeyCode::ArrowLeft | KeyCode::ArrowRight
                    );
                    if handled && key.state == winit::event::ElementState::Pressed {
                        match code {
                            KeyCode::Space if !key.repeat => self.replay_ui.toggle(playing),
                            KeyCode::ArrowLeft => self.replay_ui.skip(playing, -skip),
                            KeyCode::ArrowRight => self.replay_ui.skip(playing, skip),
                            _ => {}
                        }
                    }
                    if handled {
                        return;
                    }
                }
                playing.window_event(window, event, &self.host.ui, consumed);
                return;
            }
            // An overlay holds the input: the match only follows releases and focus.
            playing.window_event(window, event, &self.host.ui, true);
        }
        // A card moves on with Space; a loaded mission begins with any key but Escape.
        if !consumed
            && let WindowEvent::KeyboardInput { event: key, .. } = event
            && key.state == winit::event::ElementState::Pressed
            && !key.repeat
            && key.physical_key
                != winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape)
            && self.flow.overlays().is_empty()
        {
            let space = key.physical_key
                == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Space);
            match self.flow.screen() {
                Screen::Step { .. } if space => {
                    self.card_next();
                    return;
                }
                Screen::Loading if self.loading.as_ref().is_some_and(loading::Loading::ready) => {
                    self.begin_loaded();
                    return;
                }
                _ => {}
            }
        }
        // Escape outside a match: one step back.
        if !consumed
            && let WindowEvent::KeyboardInput { event: key, .. } = event
            && key.state == winit::event::ElementState::Pressed
            && !key.repeat
            && key.physical_key
                == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape)
        {
            self.escape();
        }
    }

    fn escape(&mut self) {
        match self.flow.top() {
            Some(Overlay::Confirm) => {
                self.dialog = None;
                self.apply(Intent::Back);
            }
            Some(Overlay::Settings) => self.close_settings(),
            Some(Overlay::Releases) => self.close_releases(),
            Some(Overlay::Feedback) => self.close_feedback(),
            Some(Overlay::GameMenu) if self.match_menu.page != MenuPage::Main => {
                self.match_menu.page = MenuPage::Main;
            }
            Some(_) => self.apply(Intent::Back),
            None => {
                if matches!(self.flow.screen(), Screen::Loading) {
                    self.apply(Intent::Back);
                } else if matches!(self.flow.screen(), Screen::Step { .. }) {
                    // Escape skips a card or a story, as Skip does.
                    self.finish_step();
                } else {
                    self.navigate(Intent::Back);
                }
            }
        }
    }

    /// The window is closing: autosave a local match, write settings.
    pub fn quit(&mut self) {
        self.autosave();
        self.apply(Intent::Quit);
        self.save_settings();
    }

    // --- Flow ----------------------------------------------------------------------

    /// A screen change with the menu fade.
    fn navigate(&mut self, intent: Intent) {
        if self.pending.is_some() {
            return;
        }
        self.pending = Some(intent);
        self.fading_out = true;
    }

    fn apply(&mut self, intent: Intent) {
        // Leaving a networked match on purpose leaves it for good (D107).
        if matches!(intent, Intent::LeaveMatch | Intent::Quit)
            && self.playing.as_ref().is_some_and(|p| p.networked)
        {
            multiplayer::SavedSeat::clear(&self.paths);
        }
        let before = self.flow.screen().clone();
        let effects = self.flow.apply(intent);
        for effect in effects {
            match effect {
                Effect::Pause(pause) => {
                    if let Some(p) = &self.playing {
                        p.pause(pause);
                    }
                }
                Effect::EndMatch => self.end_match(),
                Effect::LeaveRoom => self.mp.leave(),
                Effect::Exit => self.requests.exit = true,
            }
        }
        let after = self.flow.screen().clone();
        if before != after {
            self.entered(&after);
        }
    }

    /// Hooks when a screen comes up.
    fn entered(&mut self, screen: &Screen) {
        let Some(data) = self.data.clone() else {
            return;
        };
        match screen {
            // Desktop apps check for updates on entering the main menu.
            Screen::MainMenu => {
                self.updater.menu_entered();
                self.play_menu_music(&data);
            }
            Screen::Skirmish => {
                if self.skirmish.map_index(&data).is_none() {
                    self.skirmish.choose_map(&data, 0);
                }
            }
            Screen::Replays => {
                self.replays.status.clear();
                self.replays.refresh();
            }
            Screen::Multiplayer => {
                self.mp.open(self.settings.multiplayer.server.as_deref());
                self.mp
                    .check_saved(multiplayer::SavedSeat::load(&self.paths));
                widgets::text(
                    &mut self.host.ui,
                    "multiplayer/name",
                    &self.settings.player_name,
                );
            }
            Screen::Campaigns | Screen::Campaign { .. } | Screen::Step { .. } => {
                self.enter_campaign(&data, screen);
            }
            _ => {}
        }
    }

    // --- Per frame -----------------------------------------------------------------

    /// One frame: boot, network, loading, the match, the UI's actions, then the UI's
    /// models. Returns what the window should do.
    pub fn update(&mut self, ctx: &mut Ctx<'_>) -> Requests {
        // The compact HUD depends on the window's width.
        let width = ctx.size[0] as f32 / ctx.scale.max(0.1);
        if (width - self.hud_width).abs() > 0.5 {
            self.hud_width = width;
            self.apply_hud();
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.25);
        self.last_frame = now;
        self.host
            .ui
            .set_viewport(ctx.size[0], ctx.size[1], ctx.scale);
        self.host.set_scale(ctx.scale);
        self.view = [
            ctx.size[0] as f32 / ctx.scale.max(0.1),
            ctx.size[1] as f32 / ctx.scale.max(0.1),
        ];
        if cfg!(debug_assertions) && (now - self.last_reload).as_secs_f32() > 0.5 {
            self.last_reload = now;
            if let Err(error) = self.host.ui.reload_if_changed() {
                tracing::warn!(%error, "ui reload");
            }
        }
        if std::mem::take(&mut self.apply_all) {
            self.apply_settings(
                ctx,
                Changed {
                    graphics: true,
                    vsync: true,
                    window: true,
                    audio: true,
                    hud: true,
                    server: false,
                    any: false,
                },
            );
        }
        if std::mem::take(&mut self.clear_actors) {
            ctx.renderer.set_actors(&[]);
        }
        if self.uploader.is_none() {
            self.uploader = Some(ctx.renderer.uploader(ctx.gpu));
        }
        self.poll_boot();
        self.poll_network();
        self.poll_updates();
        self.poll_feedback(ctx.gpu);
        self.finish_loading(ctx);
        // Text fields reach the system clipboard (copy, cut, paste) for every screen.
        let mut taken = self.host.ui.take_actions();
        taken.retain(|a| match &a.kind {
            ActionKind::Copy(text) => {
                crate::clipboard::set(text);
                false
            }
            ActionKind::PasteRequest => {
                if let Some(text) = crate::clipboard::get() {
                    self.host.ui.paste(&text);
                }
                false
            }
            _ => true,
        });
        // A click sounds, wherever it lands (D97).
        if taken
            .iter()
            .any(|a| matches!(a.kind, ActionKind::Click { .. }))
        {
            self.interface_sound("click");
        }
        // The HUD's actions and the map interface's go to the match, the rest to the
        // screens.
        let playing = self.playing.as_ref();
        let (hud, actions): (Vec<Action>, Vec<Action>) = taken.into_iter().partition(|a| {
            a.path
                .as_deref()
                .is_some_and(|p| p.starts_with("hud/") || playing.is_some_and(|m| m.owns_ui(p)))
        });
        self.update_match(ctx, hud);
        for action in actions {
            if !self.fading_out {
                self.action(&action, ctx);
            }
        }
        self.update_campaign(dt);
        self.update_fade(dt);
        self.sync(ctx);
        self.update_cursor(ctx);
        if self.playing.is_none() {
            // A match updates the audio itself (its listener and effect sounds).
            self.audio.update(&canopy_audio::Frame {
                real_dt: dt,
                render_tick: 0.0,
                speed: 0.0,
                listener: canopy_audio::Listener::new(0.0, 0.0, 1.0, 0.0),
            });
        }
        let time = (now - self.started).as_secs_f64();
        self.prepare_ui(ctx.gpu, ctx.renderer, time);
        std::mem::take(&mut self.requests)
    }

    /// The mouse cursor: the UI's (pointer over controls, text over fields), else the
    /// canvas cursor (a crosshair while choosing an attack target).
    fn update_cursor(&mut self, ctx: &Ctx<'_>) {
        use winit::window::CursorIcon;
        let Some(window) = ctx.window else {
            return;
        };
        let attack = self.flow.in_match()
            && self.playing.as_ref().is_some_and(|p| {
                matches!(
                    &p.game.play.mode,
                    crate::play::Mode::Target {
                        targeting: crate::play::orders::Targeting::Attack { .. },
                        ..
                    }
                )
            });
        let icon = match self.host.ui.cursor() {
            canopy_ui::Cursor::Pointer => CursorIcon::Pointer,
            canopy_ui::Cursor::Text => CursorIcon::Text,
            canopy_ui::Cursor::Grab => CursorIcon::Grab,
            canopy_ui::Cursor::Grabbing => CursorIcon::Grabbing,
            canopy_ui::Cursor::Default if attack => CursorIcon::Crosshair,
            canopy_ui::Cursor::Default => CursorIcon::Default,
        };
        if self.cursor != Some(icon) {
            window.set_cursor(icon);
            self.cursor = Some(icon);
        }
    }

    /// Lays out and paints the UI (with the match's world UI stand-in under the HUD) and
    /// hands the draw list to the renderer's UI pass.
    pub fn prepare_ui(&mut self, gpu: &Gpu, renderer: &mut Renderer, time: f64) {
        let layer = renderer.ui_mut(gpu);
        self.host.flush(gpu, layer);
        match (&self.playing, self.flow.in_match()) {
            (Some(playing), true) => {
                self.decorated.clone_from(self.host.ui.frame(time));
                playing.decorate(&mut self.decorated);
                layer.submit(gpu, &self.decorated);
            }
            _ => layer.submit(gpu, self.host.ui.frame(time)),
        }
    }

    fn update_fade(&mut self, dt: f32) {
        if self.fading_out {
            self.fade = (self.fade + dt / FADE_OUT).min(1.0);
            if self.fade >= 1.0 {
                self.fading_out = false;
                if let Some(intent) = self.pending.take() {
                    self.apply(intent);
                }
            }
        } else if self.booted() || self.boot.error.is_some() {
            self.fade = (self.fade - dt / FADE_IN).max(0.0);
        } else {
            // The boot screen shows at once.
            self.fade = 0.0;
        }
    }

    /// Keeps the render quality's resolution cap in step with the window size.
    pub fn resized(&mut self, renderer: &mut Renderer, gpu: &Gpu, size: [u32; 2]) {
        if self.settings.graphics.resolution.is_some() {
            renderer.set_quality(gpu, self.settings.graphics.quality(size));
        }
    }

    // --- Actions -------------------------------------------------------------------

    /// A UI action outside the match's HUD, to the screen whose prefix it has.
    pub(crate) fn action(&mut self, action: &Action, ctx: &mut Ctx<'_>) {
        let Some(name) = action.name.as_deref() else {
            return;
        };
        let Some(data) = self.data.clone() else {
            return;
        };
        let Some(named) = Named::parse(name) else {
            tracing::debug!(name, "no screen has this action");
            return;
        };
        let input = Input::of(action);
        match named {
            Named::Menu(act) => self.menu_act(act, &input),
            Named::Settings(act) => self.settings_act(act, &input, ctx),
            Named::Feedback(act) => self.feedback_act(act, &input, ctx.gpu),
            Named::Releases(act) => self.releases_act(act, &input),
            Named::Campaign(act) => self.campaign_act(act, &input, &data),
            Named::Skirmish(act) => self.skirmish_act(act, &input, &data),
            Named::Replays(act) => self.replays_act(act, &input),
            Named::Viewer(act) => {
                if let Some(playing) = &mut self.playing {
                    self.replay_ui.act(act, action, playing);
                }
            }
            Named::Multiplayer(act) => self.multiplayer_act(act, &input, &data),
            Named::Loading(act) => self.loading_act(act, &input),
            Named::Match(act) => self.match_act(act, &input),
            Named::Saves(act) => self.saves_act(act, &input),
            Named::Dialog(act) => self.dialog_act(act, &input),
        }
    }

    // --- Models into the UI ----------------------------------------------------------

    /// Shows the layouts of the screen and overlays up and pushes their models into them.
    fn sync(&mut self, ctx: &mut Ctx<'_>) {
        let screen = self.flow.screen().clone();
        let top = self.flow.top();
        let in_match = self.flow.in_match();
        let mission = self
            .playing
            .as_ref()
            .is_some_and(|p| p.newest().is_some_and(|s| s.view.mission.is_some()));
        // A menu, a dialog or a pause brings a hidden interface back.
        let mut hidden = false;
        if let Some(p) = &mut self.playing {
            if top.is_some() || p.net.paused.is_some() {
                p.game.play.interface_hidden = false;
            }
            // Cinematic mode keeps its letterbox and lines.
            hidden = p.game.play.interface_hidden && !p.game.play.cinema_on();
        }
        let shown = flow::Shown {
            replay: !hidden && self.playing.as_ref().is_some_and(|p| p.watching.is_some()),
            mission: mission && !hidden,
            result: !self.match_menu.result_hidden,
            feedback: !self.grab_due(),
        };
        for (name, show) in self.flow.documents(&shown) {
            self.host.ui.show(name, show);
        }
        // The result dialog says the outcome; the HUD's banner returns when it is hidden.
        if top == Some(Overlay::Result) && !self.match_menu.result_hidden {
            widgets::visible(&mut self.host.ui, "hud/outcome", false);
        }
        // Tooltips off (a setting) applies to the HUD while it has the input.
        let hud_active = in_match && top.is_none();
        self.host
            .ui
            .set_tooltips(self.settings.hud.tooltips || !hud_active);
        // In play, Tab and Space belong to the game and the map's hotkeys, not to focus.
        self.host.ui.set_keyboard_navigation(!hud_active);
        if let Some(fade) = self.host.ui.find("fade") {
            self.host.ui.set_opacity(fade, self.fade);
        }
        let gpu = ctx.gpu;
        match &screen {
            Screen::Boot => self.show_boot(),
            Screen::MainMenu => self.show_main_menu(),
            Screen::Campaigns | Screen::Campaign { .. } | Screen::Step { .. } => {
                self.show_campaign(gpu, &screen);
            }
            Screen::Loading => self.show_loading(gpu),
            Screen::Match => {}
            Screen::Skirmish | Screen::Replays | Screen::Multiplayer | Screen::Lobby => {
                if let Some(data) = &self.data {
                    let (host, palette) = (&mut self.host, &self.palette);
                    match screen {
                        Screen::Skirmish => {
                            let name = self.settings.player_name.trim();
                            self.skirmish.show(host, gpu, data, palette, name);
                        }
                        Screen::Replays => self.replays.show(host, gpu, data, palette),
                        Screen::Multiplayer => self.mp.show_list(host, gpu, data, palette, false),
                        _ => self.mp.show_lobby(host, gpu, data, palette),
                    }
                }
            }
        }
        if in_match {
            self.show_match(ctx);
        }
        match top {
            Some(Overlay::Settings) => {
                self.settings_ui
                    .show(&mut self.host, &self.settings, &self.catalog)
            }
            Some(Overlay::Saves) => self.show_saves(),
            Some(Overlay::Confirm) => self.show_dialog(),
            Some(Overlay::Releases) => self.releases.show(&mut self.host, gpu, &self.updater),
            Some(Overlay::Feedback) => self.feedback.form.show(&mut self.host.ui),
            Some(Overlay::GameMenu | Overlay::Result) | None => {}
        }
    }

    // --- Drawing -------------------------------------------------------------------

    /// Records the frame: the match (when one shows) into `output`, then the UI into
    /// `ui_view` (a non-sRGB view of the same target).
    pub fn render(
        &mut self,
        ctx: &mut Ctx<'_>,
        output: &wgpu::TextureView,
        ui_view: &wgpu::TextureView,
    ) -> Option<&canopy_render::FrameReport> {
        if let (Some(playing), true) = (&mut self.playing, self.flow.in_match()) {
            let mut host = Host {
                window: ctx.window,
                gpu: ctx.gpu,
                renderer: ctx.renderer,
                ui: &mut self.host.ui,
                audio: &mut self.audio,
                size: ctx.size,
                scale: ctx.scale,
            };
            return Some(playing.render(&mut host, output, ui_view));
        }
        let mut encoder = ctx
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("ui") });
        let clear = wgpu::Color {
            r: 0.0306,
            g: 0.0509,
            b: 0.0588,
            a: 1.0,
        };
        ctx.renderer
            .ui_mut(ctx.gpu)
            .encode_alone(&mut encoder, ui_view, Some(clear));
        ctx.gpu.queue.submit([encoder.finish()]);
        None
    }
}

/// What the match follows of the settings.
fn play_options(settings: &Settings, catalog: &[keys::Entry]) -> PlayOptions {
    PlayOptions {
        keymap: Keymap::new(&settings.keys, catalog),
        always_health_bars: settings.hud.always_show_health_bars,
        delivery_text: settings.gameplay.delivery_text,
        lens: settings.gameplay.lens(),
        scroll: settings.gameplay.scroll_speeds(),
    }
}

#[cfg(test)]
mod tests {
    use super::Named;
    use std::path::Path;

    fn actions(value: &serde_json::Value, out: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    match value {
                        serde_json::Value::String(name) if key == "action" => {
                            out.push(name.clone());
                        }
                        _ => actions(value, out),
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|v| actions(v, out)),
            _ => {}
        }
    }

    /// Every action a layout names with a screen's prefix (`menu.`, `lobby.`…) reaches
    /// that screen; actions without one are the match HUD's.
    #[test]
    fn every_screen_action_of_the_layouts_has_its_screen() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../config/ui/layouts");
        let mut unknown = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("layouts") {
            let path = entry.expect("layout").path();
            let text = std::fs::read_to_string(&path).expect("layout reads");
            let json: serde_json::Value = serde_json::from_str(&text).expect("layout parses");
            let mut names = Vec::new();
            actions(&json, &mut names);
            unknown.extend(
                names
                    .into_iter()
                    .filter(|n| n.contains('.') && Named::parse(n).is_none())
                    .map(|n| format!("{}: {n}", path.display())),
            );
        }
        assert!(unknown.is_empty(), "actions no screen has: {unknown:#?}");
    }
}
