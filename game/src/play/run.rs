//! A running match: the simulation thread, the live scene, the camera, the in-match
//! controller, the HUD, the debug overlay and effect sounds, behind a small API for the
//! screens around it (`screens::in_match::Playing`), which own the window, the UI and
//! the audio:
//!
//! - [`InMatch::start`] from a loaded world and its session,
//! - [`InMatch::window_event`] for every window event (after the UI saw it),
//! - [`InMatch::update`] once per frame before the UI lays out,
//! - [`InMatch::act`] with the HUD's UI actions → [`Event`]s ("open the game menu"),
//! - [`InMatch::decorate`] on the UI's draw list, then [`InMatch::render`].

use super::{
    Event, Play, cinematic,
    debug::{Debug, FrameMeter, MatchTools, Stats as DebugStats},
    hud::Hud,
    input::{self, Input},
    keys::{Keymap, Shortcut},
    know::Knowledge,
    overlay,
    picking::{Body, Screen, Trees},
};
use crate::{
    live::LiveScene,
    settings::Chord,
    sim::{self, Feed, Seat, SimThread},
    view,
    world::{Loaded, Match},
};
use anyhow::Result;
use canopy_render::{
    CameraView, FrameReport, Gpu, Renderer, RtsCamera,
    camera::{EDGE_SCROLL_PIXELS, MAX_STEP_MS},
};
use canopy_sim::catalog::Catalog;
use canopy_ui::{DrawList, Ui};
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{KeyCode, ModifiersState, PhysicalKey},
    window::Window,
};

/// PageUp/PageDown wheel pixels per millisecond (old `camera.zoomIn`).
const KEY_ZOOM: f32 = 0.7;
/// Radians per second a spectator turns with Q and E.
const TURN_SPEED: f32 = 1.2;

/// How a match starts.
pub struct Start {
    /// The local player, or `None` to spectate.
    pub me: Option<u8>,
    /// Fast-forward to this tick first.
    pub tick: u32,
    pub camera: Option<crate::options::CameraSpec>,
    /// A networked seat reports its identity once the world is built.
    pub ready: Option<sim::Ready>,
    /// Control groups to restore (a loaded save), by slot.
    pub groups: Option<Vec<Vec<u32>>>,
    /// The player's name in the chat.
    pub name: Option<String>,
    /// A networked match (a lobby's, or one spectated online): the server echoes chat,
    /// paces the match and decides its pause; speed and vision tools stay off.
    pub networked: bool,
}

/// Player settings the match follows.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub keymap: Keymap,
    /// Health bars over every unit by default.
    pub always_health_bars: bool,
    /// Deliveries into the player's stock rise as "+N" text.
    pub delivery_text: bool,
    /// The camera's lens.
    pub lens: canopy_render::camera::Lens,
    /// Keyboard and edge scroll speeds, screen widths a second.
    pub scroll: [f32; 2],
}

impl Default for Options {
    fn default() -> Self {
        Self {
            keymap: Keymap::default(),
            always_health_bars: false,
            delivery_text: true,
            lens: canopy_render::camera::Lens::game(),
            scroll: [canopy_render::camera::SCROLL_SCREENS_PER_SECOND; 2],
        }
    }
}

/// What the match borrows from the game around it each frame.
pub struct Host<'a> {
    /// The window (`None` offscreen: no debug overlay).
    pub window: Option<&'a Window>,
    pub gpu: &'a Gpu,
    pub renderer: &'a mut Renderer,
    pub ui: &'a mut Ui,
    pub audio: &'a mut canopy_audio::Audio,
    /// Physical pixels.
    pub size: [u32; 2],
    /// Physical pixels per logical pixel.
    pub scale: f32,
}

pub struct InMatch {
    loaded: Loaded,
    sim: Feed,
    live: LiveScene,
    camera: RtsCamera,
    pub play: Play,
    hud: Hud,
    /// The map's own interface (D202).
    interface: super::interface::MapInterface,
    /// The map script's cues read so far (D204).
    cues: super::cues::CueReader,
    debug: Option<Debug>,
    debug_open: bool,
    content: Arc<canopy_content::Content>,
    catalog: Arc<Catalog>,
    me: Option<u8>,
    started: Instant,
    /// A developer tool's clock, the time since the start it set (`None`: the wall
    /// clock).
    clock: Option<Duration>,
    last_frame: Instant,
    /// The keys held, by the bindings' codes (the camera's holds read them even while
    /// the interface has the keyboard).
    keys: BTreeSet<&'static str>,
    modifiers: ModifiersState,
    images: BTreeSet<String>,
    /// Render targets plugged in, registered with the UI on the next frame.
    targets: Vec<(String, canopy_ui::ImageDesc)>,
    cursor: Option<(f32, f32)>,
    drag: Option<(f32, f32)>,
    focused: bool,
    last_tick: Option<u32>,
    camera_view: Option<CameraView>,
    /// The RTS focus before a mission cinematic moved the view.
    cinematic_focus: Option<[f32; 2]>,
    /// The shot (start, length) whose return to the game's camera was handed over.
    returned: Option<(u32, u32)>,
    /// The sides shot presets took while a cinematic lasts.
    sides: super::presets::Sides,
    /// The `@portrait` target shows a cinematic line's speaker.
    pub live_speaker: bool,
    screen: Option<Screen>,
    stats: DebugStats,
    /// Frame times for the debug overlay.
    meter: FrameMeter,
    /// When the overlay last sampled the GPU time.
    gpu_sampled: Instant,
    /// The debug overlay's speed, reveal and fog perspective.
    tools: MatchTools,
    /// The cinematic lens.
    lens: cinematic::Lens,
    /// The mission's camera shot, resolved on the simulation thread.
    shot: Option<super::shots::Frames>,
    networked: bool,
    /// The snapshots' generation last seen (a replay seek starts a new one).
    generation: u32,
    /// Autoplay as of the simulation thread's last loop, when the match has it.
    autoplay: Option<sim::AutoplayLive>,
    /// The camera's focus autoplay set last frame, and when the viewer last moved it away
    /// (the camera then stays theirs for [`FOLLOW_PAUSE`]).
    followed: Option<[f32; 2]>,
    camera_moved: Option<Instant>,
    /// Answers, alerts, music, ambience, lines and the end's sting (D97).
    sounds: super::sounds::MatchSounds,
}

/// How long autoplay's camera leaves the view to a viewer who moved it.
const FOLLOW_PAUSE: Duration = Duration::from_secs(6);
/// How quickly autoplay's camera closes on the action, seconds (exponential).
const FOLLOW_SECONDS: f32 = 0.8;

impl InMatch {
    /// Uploads the scene, starts `game` on the simulation thread and attaches the HUD.
    pub fn start(
        gpu: &Gpu,
        renderer: &mut Renderer,
        ui: &mut Ui,
        audio: &mut canopy_audio::Audio,
        loaded: Loaded,
        game: Match,
        start: Start,
    ) -> Result<Self> {
        Self::begin(gpu, renderer, ui, audio, loaded, game, start, false)
    }

    /// [`InMatch::start`] for a developer tool, which steps the match itself
    /// ([`InMatch::stepped`]) and sets its clock ([`InMatch::advance_clock`]).
    #[cfg(feature = "dev-tools")]
    pub fn start_stepped(
        gpu: &Gpu,
        renderer: &mut Renderer,
        ui: &mut Ui,
        audio: &mut canopy_audio::Audio,
        loaded: Loaded,
        game: Match,
        start: Start,
    ) -> Result<Self> {
        let mut this = Self::begin(gpu, renderer, ui, audio, loaded, game, start, true)?;
        this.clock = Some(Duration::ZERO);
        Ok(this)
    }

    #[allow(clippy::too_many_arguments)]
    fn begin(
        gpu: &Gpu,
        renderer: &mut Renderer,
        ui: &mut Ui,
        audio: &mut canopy_audio::Audio,
        mut loaded: Loaded,
        game: Match,
        start: Start,
        stepped: bool,
    ) -> Result<Self> {
        let _span = tracing::info_span!("match_start").entered();
        renderer.set_environment(gpu, loaded.environment.clone());
        match loaded.upload.take() {
            Some(upload) => renderer.install_world(gpu, upload),
            None => renderer.load_world(gpu, &loaded.pack, &loaded.scene.world)?,
        }
        crate::light_bake::light_world(renderer, gpu, &loaded.cache);
        renderer.set_actors(&[]);
        // No fog until the match's first view says otherwise (not the last match's).
        renderer.set_fog(gpu, None);
        let loaded_sandbox = loaded.sandbox;
        let content = game.world.catalog().content.clone();
        let catalog = Arc::new(Catalog::new(content.clone()));
        // Names and controllers for the observer panel.
        let players: Vec<(u8, String, bool)> = game
            .world
            .setup()
            .slots
            .iter()
            .map(|s| {
                (
                    s.player,
                    s.name
                        .clone()
                        .unwrap_or_else(|| tr!("hud.player", number = s.player + 1)),
                    s.kind == canopy_sim::SlotKind::Ai,
                )
            })
            .collect();
        let terrain = game.world.terrain().clone();
        let seat = start.me.map_or(Seat::Observer, Seat::Player);
        let view0 = Arc::new(seat.view(&game.world));
        let commands = game.session.commands();
        let mut camera = view::initial(start.camera, &loaded.scene);
        if start.me.is_some() {
            // Players keep the game's zoom range.
            camera.zoom_range = canopy_render::camera::game_zoom();
            // The player's start, else (a mission that places the player's units without
            // one) the player's first unit.
            let first_own = || {
                let me = canopy_content::placement::Owner::Player(start.me?);
                view0
                    .entities
                    .iter()
                    .find(|e| !e.remembered && e.public.owner == me)
                    .map(|e| {
                        [
                            e.public.position.x as f32 / 1000.0,
                            e.public.position.y as f32 / 1000.0,
                        ]
                    })
            };
            if start.camera.is_none()
                && let Some(focus) = start
                    .me
                    .and_then(|p| loaded.scene.starts.get(usize::from(p)).copied())
                    .or_else(first_own)
            {
                camera.look_at(focus[0], focus[1]);
            }
        }
        // Effects, world UI, the minimap's background and the portrait image, before the
        // world moves to the simulation thread and before any live model is drawn.
        let mut live = LiveScene::default();
        {
            let _span = tracing::info_span!("match_effects").entered();
            // The effects the match can reach, loaded by the loader when it had the GPU.
            let evaluator = loaded.effects.take().unwrap_or_else(|| {
                canopy_scene::effects::frame::EffectEvaluator::new(
                    game.presenter.effects.effect_table().clone(),
                )
            });
            live.attach_reached_effects(renderer, gpu, &loaded.pack, evaluator);
        }
        {
            let _span = tracing::info_span!("match_world_ui").entered();
            live.attach_world_ui(
                &loaded.data,
                &loaded.pack,
                &content,
                loaded.scene.colors.clone(),
            );
        }
        live.world_ui_input.viewer = start.me;
        renderer.bake_minimap(gpu, loaded.scene.size, loaded.scene.minimap, MINIMAP_PIXELS);
        renderer.set_portrait(gpu, None, PORTRAIT_PIXELS);
        let hud_span = tracing::info_span!("match_hud").entered();
        let mut hud = Hud::new();
        hud.configure(&content, game.world.setup(), start.me);
        let sounds = super::sounds::MatchSounds::new(
            &content,
            game.world.setup(),
            start.me,
            loaded.music.clone(),
            loaded.ambience.clone(),
        );
        drop(hud_span);
        let layouts = game
            .world
            .mission()
            .map(|m| m.script.mission.interface.clone())
            .unwrap_or_default();
        hud.map_stats = game
            .world
            .mission()
            .map(|m| m.script.mission.stats.clone())
            .unwrap_or_default();
        let scripted = game
            .world
            .mission()
            .is_some_and(|m| !m.script.mission.script.is_empty());
        let sim = match stepped {
            #[cfg(feature = "dev-tools")]
            true => Feed::Stepped(Box::new(sim::Stepped::new(
                game.world,
                game.session,
                game.driver,
                game.presenter,
                seat,
            ))),
            _ => Feed::Thread(SimThread::start(
                game.world,
                game.session,
                game.driver,
                game.presenter,
                sim::TICK,
                start.tick,
                seat,
                start.ready,
            )),
        };
        let know = Knowledge::new(content.clone(), catalog.clone(), view0, start.me);
        let mut play = Play::new(know, terrain, Box::new(commands));
        play.set_trees(Arc::new(Trees::of_scene(
            &loaded.pack,
            &loaded.scene.world.statics,
            &loaded.scene.tree_slots,
        )));
        play.echo_chat = !start.networked;
        play.scripted = scripted;
        play.name = start.name;
        for (slot, ids) in start.groups.iter().flatten().enumerate() {
            play.groups.assign(slot, ids);
        }
        hud.minimap_area = loaded.scene.minimap;
        hud.players = players;
        hud.palette = palette_bytes(&loaded.scene.colors);
        hud.attach(ui);
        let interface = if layouts.is_empty() {
            super::interface::MapInterface::default()
        } else {
            super::interface::MapInterface::build(ui, &content, &layouts)
        };
        // Effect sounds: the pack's sounds once, the content's layers per match.
        if audio.library().is_empty()
            && let Err(e) = audio.load(&loaded.pack)
        {
            tracing::warn!(error = %e, "effect sounds not loaded");
        }
        audio.clear_game();
        audio.bind(&content);
        sounds.begin(audio, &content);
        let now = Instant::now();
        let mut this = Self {
            loaded,
            sim,
            live,
            camera,
            play,
            hud,
            interface,
            cues: Default::default(),
            debug: None,
            // Opens the overlay at start (smoke tests of the window path).
            debug_open: std::env::var_os("CANOPY_DEBUG_OVERLAY").is_some(),
            content,
            catalog,
            me: start.me,
            started: now,
            clock: None,
            last_frame: now,
            keys: BTreeSet::new(),
            modifiers: ModifiersState::empty(),
            images: BTreeSet::new(),
            targets: Vec::new(),
            cursor: None,
            drag: None,
            focused: true,
            last_tick: None,
            camera_view: None,
            cinematic_focus: None,
            returned: None,
            sides: super::presets::Sides::default(),
            live_speaker: false,
            screen: None,
            stats: DebugStats::default(),
            meter: FrameMeter::new(now),
            gpu_sampled: now,
            tools: MatchTools {
                speed: 1.0,
                reveal: start.me.is_none(),
                perspective: start.me,
                network: false,
            },
            networked: start.networked,
            lens: cinematic::Lens::default(),
            shot: None,
            generation: 0,
            autoplay: None,
            followed: None,
            camera_moved: None,
            sounds,
        };
        this.stats.networked = start.networked;
        this.stats.players = this
            .hud
            .players
            .iter()
            .map(|(slot, name, _)| (*slot, name.clone()))
            .collect();
        // Sandbox maps start revealed for a local player, as in the old game.
        if loaded_sandbox && start.me.is_some() && !start.networked {
            this.set_tools(MatchTools {
                reveal: true,
                ..this.tools
            });
        }
        // The HUD shows the minimap and the live portrait.
        let targets = [
            (
                "@minimap",
                MINIMAP_TEXTURE,
                MINIMAP_PIXELS,
                renderer.minimap_view().cloned(),
            ),
            (
                "@portrait",
                PORTRAIT_TEXTURE,
                PORTRAIT_PIXELS,
                renderer.portrait_view().cloned(),
            ),
        ];
        for (name, id, pixels, view) in targets {
            if let Some(view) = view {
                this.plug_render_target(
                    gpu,
                    renderer,
                    name,
                    canopy_ui::TextureId(id),
                    &view,
                    [pixels; 2],
                );
            }
        }
        Ok(this)
    }

    /// Applies the debug overlay's match tools (single player only, as the old ones):
    /// the simulation's pace, and whose view the picture shows. A new perspective clears
    /// the selection (old `onVision`).
    fn set_tools(&mut self, mut tools: MatchTools) {
        self.play.show_network = tools.network;
        if self.networked {
            self.tools.network = tools.network;
            return;
        }
        if !tools.reveal && tools.perspective.is_none() {
            // An observer leaving the revealed map looks through the first player's fog.
            tools.perspective = self.stats.players.first().map(|&(slot, _)| slot);
        }
        if tools.speed != self.tools.speed {
            self.sim.control(sim::Control::Speed(tools.speed));
        }
        let shown = |t: &MatchTools| {
            if t.reveal {
                Some(Seat::Observer)
            } else {
                t.perspective.map(Seat::Player)
            }
        };
        let (before, after) = (shown(&self.tools), shown(&tools));
        if before != after {
            let own = self.me.map_or(Seat::Observer, Seat::Player);
            self.sim
                .control(sim::Control::Shown(after.filter(|&s| s != own)));
            if tools.perspective != self.tools.perspective {
                self.play.select(Vec::new(), None);
            }
        }
        self.tools = tools;
    }

    /// A replay (D60): the replay's own statistics replace the observer panel.
    pub fn set_replay(&mut self) {
        self.hud.hide_observer = true;
    }

    /// Whose vision the picture shows: a player's fog of war, or everything (`None`). The
    /// debug overlay's reveal and fog perspective, as a replay's control.
    pub fn set_vision(&mut self, player: Option<u8>) {
        self.set_tools(MatchTools {
            reveal: player.is_none(),
            perspective: player,
            ..self.tools
        });
    }

    /// The player whose vision shows (`None`: everything).
    pub fn vision(&self) -> Option<u8> {
        if self.tools.reveal {
            None
        } else {
            self.tools.perspective
        }
    }

    /// Follows the player's settings (shortcuts, health bars).
    pub fn set_options(&mut self, options: &Options) {
        self.play.keymap = options.keymap.clone();
        self.play.always_health_bars = options.always_health_bars;
        self.play.delivery_text = options.delivery_text;
        self.play.scroll = options.scroll;
        self.camera.set_lens(options.lens);
    }

    /// Plugs a render target another system draws into the HUD: `"@minimap"` or
    /// `"@portrait"` (the image names `hud.json` shows), `id` a texture id below
    /// [`canopy_render::ui::FIRST_PACK_TEXTURE`], `size` its pixel size. The HUD shows
    /// it from the next frame.
    pub fn plug_render_target(
        &mut self,
        gpu: &canopy_render::Gpu,
        renderer: &mut Renderer,
        name: &str,
        id: canopy_ui::TextureId,
        view: &wgpu::TextureView,
        size: [u32; 2],
    ) {
        renderer.ui_mut(gpu).set_texture(gpu, id, view);
        let mut desc = canopy_ui::ImageDesc::new(id, size[0] as f32, size[1] as f32);
        // The renderer's images are sRGB textures with premultiplied alpha.
        desc.premultiplied = true;
        desc.srgb_view = true;
        self.targets.push((name.to_owned(), desc));
        match name {
            "@minimap" => self.hud.minimap = true,
            "@portrait" => self.hud.live_portrait = true,
            _ => {}
        }
    }

    /// Where the match's ticks come from (pause, save, chat, notices).
    pub fn sim(&self) -> &Feed {
        &self.sim
    }

    /// The match a developer tool steps (`None` on the simulation thread).
    #[cfg(feature = "dev-tools")]
    pub fn stepped(&mut self) -> Option<&mut sim::Stepped> {
        match &mut self.sim {
            Feed::Stepped(s) => Some(s),
            Feed::Thread(_) => None,
        }
    }

    /// Moves a developer tool's clock on, as the window's frames would.
    #[cfg(feature = "dev-tools")]
    pub fn advance_clock(&mut self, by: Duration) {
        self.clock = Some(self.clock.unwrap_or_default() + by);
    }

    /// What the match was loaded with (its scene, pack and content).
    #[cfg(feature = "dev-tools")]
    pub fn loaded(&self) -> (&Loaded, &canopy_content::Content) {
        (&self.loaded, &self.content)
    }

    /// The camera and screen of the latest frame.
    #[cfg(feature = "dev-tools")]
    pub fn screen(&self) -> Option<Screen> {
        self.screen
    }

    /// Points the game's camera at a ground point (cells).
    #[cfg(feature = "dev-tools")]
    pub fn look_at(&mut self, x: f32, z: f32) {
        self.camera.look_at(x, z);
    }

    /// The camera's lens, as the settings set it.
    #[cfg(feature = "dev-tools")]
    pub fn set_lens(&mut self, lens: canopy_render::camera::Lens) {
        self.camera.set_lens(lens);
    }

    /// World input, as the window's events give it after the UI.
    #[cfg(feature = "dev-tools")]
    pub fn input(&mut self, input: &Input) {
        self.play.input(input, self.loaded.scene.terrain());
    }

    /// Seconds since the match started on its clock (the interface's time).
    #[cfg(feature = "dev-tools")]
    pub fn seconds(&self) -> f64 {
        (self.now() - self.started).as_secs_f64()
    }

    /// The frame's time: the wall clock, or a developer tool's.
    fn now(&self) -> Instant {
        self.clock.map_or_else(Instant::now, |d| self.started + d)
    }

    /// The presented ticks at hand.
    pub fn live(&self) -> &LiveScene {
        &self.live
    }

    pub fn camera(&self) -> &RtsCamera {
        &self.camera
    }

    /// Where the camera's zoom stands in its range: 0 nearest, 1 furthest (the world's
    /// sounds step back as it rises, D97).
    fn zoom_share(&self) -> f32 {
        let (near, far) = self.camera.zoom_range;
        ((self.camera.zoom() - near) / (far - near).max(1e-3)).clamp(0.0, 1.0)
    }

    /// Whether the simulation thread has stopped (it only stops when asked, or by
    /// panicking).
    pub fn stopped(&self) -> bool {
        self.sim.finished()
    }

    /// Releases held keys and drags (an overlay took the input).
    pub fn release_input(&mut self) {
        self.keys.clear();
        self.drag = None;
        self.play
            .input(&Input::FocusLost, self.loaded.scene.terrain());
    }

    /// Routes a window event the UI has seen (`consumed`: it took it): the debug
    /// overlay, then the world.
    pub fn window_event(
        &mut self,
        window: Option<&Window>,
        event: &WindowEvent,
        ui: &Ui,
        consumed: bool,
    ) {
        if let WindowEvent::ModifiersChanged(m) = event {
            self.modifiers = m.state();
        }
        if let WindowEvent::KeyboardInput { event: key, .. } = event
            && key.state == ElementState::Pressed
            && !key.repeat
            && let PhysicalKey::Code(code) = key.physical_key
            && !ui.wants_keyboard()
        {
            let shortcuts = Chord::of(code, self.modifiers)
                .map(|c| self.play.keymap.pressed(&c))
                .unwrap_or_default();
            if code == KeyCode::F9 || shortcuts.contains(&Shortcut::Debug) {
                self.debug_open = !self.debug_open;
                return;
            }
            // Autoplay: take over, or play it faster or slower.
            if let Some(a) = self.autoplay.as_ref().filter(|a| a.on) {
                let speeds = sim::AUTOPLAY_SPEEDS;
                let at = speeds.iter().position(|&s| s >= a.speed).unwrap_or(0);
                let control = if shortcuts.contains(&Shortcut::TakeOver) {
                    Some(sim::AutoplayControl::TakeOver)
                } else if shortcuts.contains(&Shortcut::AutoplayFaster) {
                    Some(sim::AutoplayControl::Speed(
                        speeds[(at + 1).min(speeds.len() - 1)],
                    ))
                } else if shortcuts.contains(&Shortcut::AutoplaySlower) {
                    Some(sim::AutoplayControl::Speed(speeds[at.saturating_sub(1)]))
                } else {
                    None
                };
                if let Some(control) = control {
                    self.sim.control(sim::Control::Autoplay(control));
                    return;
                }
            }
            // Spectators jump to the largest fight.
            if code == KeyCode::KeyB
                && self.me.is_none()
                && !consumed
                && let Some([x, z]) = self.live.newest().and_then(|s| s.presentation.battle)
            {
                self.camera.look_at(x, z);
            }
        }
        if let (Some(debug), Some(window)) = (&mut self.debug, window)
            && debug.event(window, event)
        {
            return;
        }
        // The world keeps track of keys and modifiers even when the UI took the event.
        match event {
            WindowEvent::KeyboardInput { event: key, .. } => {
                if let PhysicalKey::Code(code) = key.physical_key
                    && let Some(code) = crate::settings::keys::code_name(code)
                {
                    match key.state {
                        ElementState::Pressed => {
                            self.keys.insert(code);
                        }
                        ElementState::Released => {
                            self.keys.remove(code);
                        }
                    }
                }
                if ui.wants_keyboard() {
                    return;
                }
            }
            WindowEvent::Focused(focused) => {
                self.focused = *focused;
                if !focused {
                    self.keys.clear();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = (position.x as f32, position.y as f32);
                if let Some(from) = self.drag {
                    // Grab panning from the centre ray (old `panPersp`), clamped at once.
                    let size = self.screen.map_or([1.0, 1.0], |s| s.size);
                    let aspect = size[0] / size[1].max(1.0);
                    let rts = view::frame(&mut self.camera, aspect, &self.loaded.scene);
                    let [mx, mz] = view::grab_pan(&rts, size, p.0 - from.0, p.1 - from.1);
                    self.camera.focus[0] += mx;
                    self.camera.focus[1] += mz;
                    view::frame(&mut self.camera, aspect, &self.loaded.scene);
                    self.drag = Some(p);
                }
                self.cursor = Some(p);
            }
            WindowEvent::CursorLeft { .. } => self.cursor = None,
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Middle,
                ..
            } => {
                self.drag = (*state == ElementState::Pressed && !consumed)
                    .then_some(self.cursor)
                    .flatten();
            }
            WindowEvent::MouseWheel { delta, .. } if !consumed => {
                let pixels = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * 16.0 * 6.25,
                    MouseScrollDelta::PixelDelta(p) => -p.y as f32,
                };
                self.camera.wheel(pixels);
            }
            _ => {}
        }
        let Some(input) = input::translate(event) else {
            return;
        };
        let terrain = self.loaded.scene.terrain();
        match input {
            // The world follows the pointer everywhere (a box drag may cross the HUD) but
            // hovers nothing under the HUD.
            Input::PointerMoved(_) => {
                self.play.set_over_ui(consumed);
                self.play.input(&input, terrain);
                return;
            }
            // A release always reaches the world: it ends a press that began there.
            Input::Button { pressed: false, .. } => {
                self.play.input(&input, terrain);
                return;
            }
            Input::Key { pressed: false, .. } => {
                self.play.input(&input, terrain);
                return;
            }
            Input::Button { .. } if consumed => return,
            _ => {}
        }
        if consumed && !matches!(input, Input::Modifiers(_) | Input::FocusLost) {
            return;
        }
        self.play.input(&input, terrain);
    }

    /// The (interpolated) tick the picture shows.
    pub fn shown_tick(&self) -> f32 {
        self.live.shown as f32
    }

    /// The unit speaking the line on screen, if any.
    fn speaker(&self) -> Option<u32> {
        let view = &self.play.knowledge().view;
        let line = view.mission.as_ref()?.dialogue.as_ref()?;
        (view.tick < line.until || line.remaining > 0)
            .then_some(line.actor)
            .flatten()
            .map(|a| a.0)
    }

    /// The view of a mission's saved-camera shot (`Camera.Show`): while cinematic
    /// mode lasts, and while a blend back to the game's camera runs; once that blend
    /// ends, the game's camera looks where it returned to and is the player's again.
    fn shot_view(
        &mut self,
        aspect: f32,
        actors: Option<&canopy_render::actors::ActorsGpu>,
    ) -> Option<CameraView> {
        let frames = self.shot?;
        let tick = self.live.shown as f32;
        if let Some(target) = frames.returned(tick) {
            let key = (frames.start, frames.ticks);
            if self.returned != Some(key) {
                self.returned = Some(key);
                if let Some([x, z]) = target {
                    self.camera.look_at(x, z);
                }
                self.cinematic_focus = None;
            }
            return None;
        }
        if !self.play.cinema_on() && frames.progress(tick) >= 1.0 {
            self.sides.clear();
            return None;
        }
        let terrain = self.loaded.scene.terrain();
        let stage = super::presets::Live {
            live: &self.live,
            actors,
            obstacles: &self.loaded.obstacles,
            ground: terrain,
            size: self.loaded.scene.size as f32,
        };
        let sides = &mut self.sides;
        let saved = frames.at(tick, &self.camera, aspect, &mut |p| {
            super::presets::place(p, &stage, aspect, Some(&mut *sides))
        });
        Some(saved.view(aspect, terrain))
    }

    /// Whether a held key holds `shortcut` (camera keys from the player's bindings).
    fn held(&self, shortcut: Shortcut) -> bool {
        self.play
            .keymap
            .codes(shortcut)
            .any(|k| self.keys.contains(k))
    }

    fn update_camera(&mut self, size: [u32; 2], scale: f32, dt_ms: f32, free: bool, typing: bool) {
        // A cinematic ignores panning and zoom: it looks at its scene and gives the view
        // back afterwards.
        let cinematic = self.play.cinematic();
        self.lens.update(cinematic, dt_ms);
        match (cinematic, self.cinematic_focus) {
            (true, None) => self.cinematic_focus = Some(self.camera.focus),
            (false, Some([x, z])) => {
                self.camera.look_at(x, z);
                self.cinematic_focus = None;
            }
            _ => {}
        }
        // Autoplay's camera follows the action (its fight, its hero, its army) unless the
        // viewer moved the view away lately.
        if let Some(a) = self.autoplay.as_ref().filter(|a| a.on)
            && !cinematic
        {
            let now = self.now();
            if let Some(f) = self.followed
                && ((f[0] - self.camera.focus[0]).abs() > 0.01
                    || (f[1] - self.camera.focus[1]).abs() > 0.01)
            {
                self.camera_moved = Some(now);
            }
            let paused = self.camera_moved.is_some_and(|t| now - t < FOLLOW_PAUSE);
            match (a.focus, paused) {
                (Some([x, z]), false) => {
                    let k = 1.0 - (-dt_ms / 1000.0 / FOLLOW_SECONDS).exp();
                    let [fx, fz] = self.camera.focus;
                    self.camera.look_at(fx + (x - fx) * k, fz + (z - fz) * k);
                    self.followed = Some(self.camera.focus);
                }
                _ => self.followed = None,
            }
        } else {
            self.followed = None;
        }
        let steer = free && !typing && !cinematic;
        let mut dir = [0.0f32, 0.0];
        let mut edge_dir = [0.0f32, 0.0];
        if steer {
            if self.held(Shortcut::PanLeft) {
                dir[0] -= 1.0;
            }
            if self.held(Shortcut::PanRight) {
                dir[0] += 1.0;
            }
            if self.held(Shortcut::PanUp) {
                dir[1] += 1.0;
            }
            if self.held(Shortcut::PanDown) {
                dir[1] -= 1.0;
            }
        }
        if let (Some((x, y)), true, None, true) = (self.cursor, self.focused, self.drag, steer) {
            let edge = EDGE_SCROLL_PIXELS * scale;
            if x <= edge {
                edge_dir[0] -= 1.0;
            } else if x >= size[0] as f32 - edge {
                edge_dir[0] += 1.0;
            }
            if y <= edge {
                edge_dir[1] += 1.0;
            } else if y >= size[1] as f32 - edge {
                edge_dir[1] -= 1.0;
            }
        }
        // Keyboard and edge scroll each at their own speed (D173); both at once go no
        // faster than the quicker of the two.
        let [key_speed, edge_speed] = self.play.scroll;
        let speed = match (dir != [0.0; 2], edge_dir != [0.0; 2]) {
            (true, true) => key_speed.max(edge_speed),
            (true, false) => key_speed,
            _ => edge_speed,
        };
        let dir = [
            (dir[0] + edge_dir[0]).clamp(-1.0, 1.0),
            (dir[1] + edge_dir[1]).clamp(-1.0, 1.0),
        ];
        self.camera.pan_for(dir, dt_ms, speed);
        let step = dt_ms.min(MAX_STEP_MS);
        if self.me.is_none() && steer {
            // Spectators may turn the view.
            if self.keys.contains("KeyQ") {
                self.camera.yaw += TURN_SPEED * step / 1000.0;
            }
            if self.keys.contains("KeyE") {
                self.camera.yaw -= TURN_SPEED * step / 1000.0;
            }
        }
        if steer && self.held(Shortcut::ZoomIn) {
            self.camera.wheel(-step * KEY_ZOOM);
        }
        if steer && self.held(Shortcut::ZoomOut) {
            self.camera.wheel(step * KEY_ZOOM);
        }
        self.camera.update(dt_ms);
    }

    /// Advances the frame up to the HUD's contents: the camera (`free`: no overlay holds
    /// the input), the newest view and the interpolated scene, the controller, the
    /// placement ghost, the world UI, the HUD, the script's cues and the sounds. The UI
    /// lays out after this.
    pub fn update(&mut self, host: &mut Host<'_>, free: bool) {
        let now = self.now();
        let dt_ms = (now - self.last_frame).as_secs_f32() * 1000.0;
        self.last_frame = now;
        let since_start = now - self.started;
        self.open_debug(host);
        // Autoplay: its refusals are not the player's to read.
        self.autoplay = self.sim.live().autoplay;
        self.play.quiet_facts = self.autoplay.as_ref().is_some_and(|a| a.on);
        let typing = host.ui.wants_keyboard();
        self.update_camera(host.size, host.scale, dt_ms, free, typing);
        let live_started = Instant::now();
        let newest = self.poll_snapshots(host, now);
        let live_ms = live_started.elapsed().as_secs_f32() * 1000.0;
        let camera_view = self.frame_camera(host);
        if let Some(s) = &newest {
            self.update_controller(s, since_start);
        }
        let seconds = since_start.as_secs_f32();
        self.draw_world_ui(host, newest.as_deref(), &camera_view, seconds);
        let ui_started = Instant::now();
        self.update_interface(host);
        self.stats.ui_ms = ui_started.elapsed().as_secs_f32() * 1000.0;
        self.apply_script_cues(host.audio);
        self.update_sounds(host.audio, dt_ms, &camera_view);
        self.sample_stats(newest.as_deref(), live_ms, dt_ms, now);
    }

    /// The debug overlay, made once a window is at hand, open as asked.
    fn open_debug(&mut self, host: &mut Host<'_>) {
        if self.debug.is_none()
            && let Some(window) = host.window
        {
            let format = host.renderer.ui_mut(host.gpu).format();
            self.debug = Some(Debug::new(window, &host.gpu.device, format));
        }
        if let Some(debug) = &mut self.debug {
            debug.open = self.debug_open;
        }
    }

    /// Takes the newest snapshots and interpolates the scene to the render clock; the
    /// bodies' sounds play every new tick once, in order. The newest snapshot.
    fn poll_snapshots(&mut self, host: &mut Host<'_>, now: Instant) -> Option<Arc<sim::Snapshot>> {
        self.live.poll(self.sim.mailbox());
        self.live
            .frame(host.renderer, host.gpu, &self.loaded.pack, now);
        let newest = self.live.newest().cloned()?;
        if newest.generation != self.generation {
            // The world jumped (a replay seek): sounds and light follow from here.
            self.generation = newest.generation;
            self.last_tick = None;
        }
        // One-shots of every tick, once, in order.
        for snap in self.live.snapshots() {
            if self.last_tick.is_none_or(|t| snap.tick() > t) {
                super::sounds::bodies(host.audio, &snap.presentation.sounds, false);
            }
        }
        if self.last_tick != Some(newest.tick()) {
            // Loops of the newest tick: what is in a sounding state now.
            super::sounds::bodies(host.audio, &newest.presentation.sounds, true);
        }
        self.last_tick = Some(newest.tick());
        self.hud.colonies = newest.colonies.clone();
        self.shot = newest.scene;
        Some(newest)
    }

    /// The frame's camera: a mission's saved-camera shot, else the game's camera through
    /// the cinematic lens. Giant canopies open around units in the overhead view only (a
    /// shot would cut holes at eye level).
    fn frame_camera(&mut self, host: &mut Host<'_>) -> CameraView {
        let aspect = host.size[0] as f32 / host.size[1].max(1) as f32;
        let rts_view = self
            .lens
            .apply(view::frame(&mut self.camera, aspect, &self.loaded.scene));
        let close = self.shot_view(aspect, host.renderer.actors());
        host.renderer.set_cutaway(
            close
                .is_none()
                .then(|| self.live.cutaway_subjects())
                .into_iter()
                .flatten(),
        );
        let camera_view = close.unwrap_or(rts_view);
        self.camera_view = Some(camera_view);
        self.screen = Some(Screen {
            camera: camera_view,
            size: [host.size[0] as f32, host.size[1] as f32],
            scale: host.scale,
        });
        camera_view
    }

    /// The controller on the newest view and the bodies the frame draws.
    fn update_controller(&mut self, newest: &sim::Snapshot, since_start: Duration) {
        let Some(screen) = self.screen else {
            return;
        };
        let mut know = Knowledge::new(
            self.content.clone(),
            self.catalog.clone(),
            newest.view.clone(),
            self.me,
        );
        know.held = newest.held.clone();
        let bodies: Vec<Body> = self
            .live
            .bodies()
            .iter()
            .map(|&(id, [radius, height], foot)| Body {
                id,
                foot,
                height,
                radius: (radius - 0.16).max(0.1),
                capsule: know.entity(id).is_some_and(|e| know.picked_by_body(e)),
            })
            .collect();
        self.play.update(
            know,
            screen,
            bodies,
            self.loaded.scene.terrain(),
            since_start,
        );
    }

    /// What play shows in the world: the placement ghost among the live models, the world
    /// UI pass, the minimap and the portrait (a cinematic line's speaker, else the
    /// selection).
    fn draw_world_ui(
        &mut self,
        host: &mut Host<'_>,
        newest: Option<&sim::Snapshot>,
        camera_view: &CameraView,
        seconds: f32,
    ) {
        let terrain = self.loaded.scene.terrain();
        let world_ui = self.play.world_ui();
        if let (Some(ghost), Some(def), Some(s)) =
            (&world_ui.ghost, &world_ui.ghost_definition, newest)
        {
            let mut instances = self.live.instances().to_vec();
            if let Some(instance) = ghost_instance(
                &self.content,
                &s.presentation,
                ghost,
                def,
                terrain,
                self.me,
                &self.loaded.scene.colors,
            ) {
                instances.push(instance);
            }
            host.renderer.set_actors(&instances);
        }
        self.live.world_ui_input = world_ui_input(&world_ui, host.scale, self.me);
        self.live.eye = Some(camera_view.eye);
        self.live.view = Some(camera_view.view_projection);
        self.live.draw_world_ui(
            host.renderer,
            host.gpu,
            camera_view,
            &self.loaded.scene,
            seconds,
        );
        let pings = self.play.minimap_pings(&self.loaded.scene.colors);
        self.live.draw_minimap(
            host.renderer,
            camera_view,
            &self.loaded.scene,
            MINIMAP_PIXELS,
            &pings,
            &self.play.minimap_alarmed(),
        );
        let speaker = self
            .play
            .cinema_on()
            .then(|| self.speaker())
            .flatten()
            .and_then(|id| self.live.portrait(id, seconds))
            .map(|s| canopy_render::PortraitSubject { close: true, ..s });
        self.live_speaker = speaker.is_some();
        let subject = speaker.or_else(|| {
            world_ui
                .selected
                .first()
                .and_then(|&id| self.live.portrait(id, seconds))
        });
        host.renderer
            .set_portrait(host.gpu, subject, PORTRAIT_PIXELS);
    }

    /// The HUD and the map's own interface, and the images they asked for (each loaded
    /// once; missing ones are not retried). Cinematic mode hides the HUD; the selection
    /// stays for when it ends (Jiri, 2026-10-25: unlike Warcraft III, which lets go of it).
    fn update_interface(&mut self, host: &mut Host<'_>) {
        let ui = &mut *host.ui;
        for (name, desc) in self.targets.drain(..) {
            ui.register_image(&name, desc);
        }
        self.hud.update(ui, &self.play);
        let mut images = Vec::new();
        self.interface.update(
            ui,
            &self.content,
            self.play.knowledge().view.mission.as_ref(),
            &mut |path| images.push(path.to_string()),
        );
        for path in images {
            self.hud.request(&path);
        }
        let cinema = self.play.cinema_on();
        host.audio.set_duck(cinema);
        ui.show("hud", !self.play.interface_hidden && !cinema);
        for name in self.hud.take_image_requests() {
            if !self.images.insert(name.clone()) {
                continue;
            }
            match host
                .renderer
                .ui_mut(host.gpu)
                .load_pack_image(host.gpu, &self.loaded.pack, &name)
            {
                Ok(desc) => {
                    ui.register_image(&name, desc);
                }
                Err(e) => tracing::debug!(image = %name, error = %e, "hud image not in the pack"),
            }
        }
    }

    /// The map script's new cues for this player (D204), each once: the camera looks,
    /// the selection changes, sounds and music play.
    fn apply_script_cues(&mut self, audio: &mut canopy_audio::Audio) {
        use canopy_sim::mission::cinema::CueKind;
        let know = self.play.knowledge().clone();
        let Some(m) = know.view.mission.as_ref() else {
            return;
        };
        for cue in self.cues.read(&m.cinema.cues, know.view.tick) {
            match &cue.kind {
                CueKind::Look { at } => {
                    self.camera
                        .look_at(at.x as f32 / 1000.0, at.y as f32 / 1000.0);
                }
                CueKind::Select { units } => {
                    let ids: Vec<u32> = units
                        .iter()
                        .copied()
                        .filter(|&id| know.entity(id).is_some())
                        .collect();
                    self.play.select(ids, None);
                }
                CueKind::Sound { .. } | CueKind::Music { .. } => {
                    super::sounds::script_cue(audio, cue);
                }
                CueKind::Ping { .. } | CueKind::Text { .. } => {}
            }
        }
    }

    /// Answers and alerts, the dialogue's voice, the end's sting, the ambience of the
    /// hour, and the listener where the camera looks.
    fn update_sounds(
        &mut self,
        audio: &mut canopy_audio::Audio,
        dt_ms: f32,
        camera_view: &CameraView,
    ) {
        let cues = self.play.take_cues();
        let know = self.play.knowledge();
        self.sounds.cues(audio, &self.content, know, cues);
        let line = know
            .view
            .mission
            .as_ref()
            .and_then(|m| m.dialogue.as_ref())
            .map(|d| (d.id, d.text.as_str()));
        self.sounds.dialogue(audio, line);
        if let (Some(outcome), Some(me)) = (&know.view.outcome, self.me) {
            let won = outcome.winner == Some(canopy_content::placement::Owner::Player(me));
            self.sounds.end(audio, &self.content, won);
        }
        let seconds = (self.live.shown * crate::format::SECONDS_PER_TICK) as f32;
        let hour = self
            .loaded
            .day
            .as_ref()
            .map_or(self.loaded.scene.hour, |d| d.hour(seconds));
        self.sounds.ambience(audio, hour);
        let focus = [camera_view.target.x, camera_view.target.z];
        let right = (camera_view.view.inverse().x_axis.truncate()).normalize_or_zero();
        audio.update(&canopy_audio::Frame {
            real_dt: dt_ms / 1000.0,
            render_tick: self.live.shown,
            speed: 1.0,
            listener: canopy_audio::Listener::new(focus[0], focus[1], right.x, right.z)
                .with_zoom(canopy_audio::zoom_gain(self.zoom_share())),
        });
    }

    /// The debug overlay's statistics of the frame and of the ticks at hand.
    fn sample_stats(
        &mut self,
        newest: Option<&sim::Snapshot>,
        live_ms: f32,
        dt_ms: f32,
        now: Instant,
    ) {
        self.stats.live_ms = live_ms;
        self.stats.selected = self.play.selection.ids().len();
        if let Some(s) = newest {
            let n = self.live.snapshots().len().max(1) as f32;
            let mean = |f: fn(&sim::TickCost) -> f32| {
                self.live
                    .snapshots()
                    .iter()
                    .map(|s| f(&s.cost))
                    .sum::<f32>()
                    / n
            };
            self.stats.tick = s.tick();
            self.stats.tick_cost = [mean(|c| c.step), mean(|c| c.view), mean(|c| c.present)];
            self.stats.slowdowns = s.slowdowns;
            self.stats.decided = s.decided;
            self.stats.late_frames = self.live.held;
            self.stats.units = s.presentation.counts.units;
            self.stats.buildings = s.presentation.counts.buildings;
            self.stats.ai =
                s.ai.clone()
                    .or_else(|| (!s.view.ai.is_empty()).then(|| Arc::new(s.view.ai.clone())));
        }
        self.stats.sent = self
            .play
            .sent
            .iter()
            .map(|(t, a)| format!("{:.1}s {a:?}", t.as_secs_f32()))
            .collect();
        self.meter
            .frame(&mut self.stats, dt_ms, now, self.live.held);
    }

    /// Whether a UI node path belongs to the map's own interface (its layouts or the
    /// built-in ones a script drives): its presses are the match's.
    pub fn owns_ui(&self, path: &str) -> bool {
        self.interface.owns(path)
    }

    /// The HUD's UI actions since the last frame (call every frame: it also closes the
    /// chat when its field lost focus). Camera requests are handled here; the rest is
    /// for the screens.
    pub fn act(&mut self, ui: &mut Ui, actions: Vec<canopy_ui::Action>) -> Vec<Event> {
        let mut rest = Vec::with_capacity(actions.len());
        for action in actions {
            let press = self.interface.press(ui, &action);
            if press.is_some() {
                // A map's button keeps no focus: its hotkeys stay its own (Tab).
                ui.focus(None);
            }
            match press {
                Some(super::interface::Press::Local) => {}
                Some(super::interface::Press::Command(command)) => self.play.press(command),
                None => rest.push(action),
            }
        }
        let mut events = self.hud.act(ui, &mut self.play, rest);
        events.extend(self.play.take_events());
        events.retain(|e| match e {
            Event::LookAt([x, z]) => {
                self.camera.look_at(*x, *z);
                false
            }
            Event::ToggleDebug => {
                self.debug_open = !self.debug_open;
                false
            }
            _ => true,
        });
        events
    }

    /// Adds the drag box under the HUD in the UI's draw list (everything else in the
    /// world is the renderer's world UI pass).
    pub fn decorate(&self, list: &mut DrawList) {
        let Some(screen) = &self.screen else {
            return;
        };
        overlay::draw(list, screen.scale, &self.play.world_ui());
        if !self.play.interface_hidden {
            self.hud.draw_motes(list, self.play.now(), screen.scale);
        }
    }

    /// Renders the frame into `output` with the UI (already submitted to the renderer's
    /// UI pass) into `ui_view`, a non-sRGB view of it, and the debug overlay on top.
    pub fn render(
        &mut self,
        host: &mut Host<'_>,
        output: &wgpu::TextureView,
        ui_view: &wgpu::TextureView,
    ) -> &FrameReport {
        let gpu = host.gpu;
        let aspect = host.size[0] as f32 / host.size[1].max(1) as f32;
        let camera_view = match self.camera_view {
            Some(v) => v,
            None => self
                .lens
                .apply(view::frame(&mut self.camera, aspect, &self.loaded.scene)),
        };
        let seconds = (self.now() - self.started).as_secs_f32();
        host.renderer.ui_mut(gpu).set_target(Some(ui_view.clone()));
        if let (Some(debug), Some(window)) = (&mut self.debug, host.window) {
            let changes = debug.run(
                window,
                gpu,
                &self.stats,
                host.renderer.quality(),
                self.tools,
            );
            if let Some(q) = changes.quality {
                host.renderer.set_quality(gpu, q);
            }
            self.sim.want_ai_summaries(changes.wants_ai);
            if let Some(tools) = changes.tools {
                self.set_tools(tools);
            }
        }
        // Passes are timed only for the debug overlay.
        host.renderer
            .set_pass_timing(gpu, self.debug.as_ref().is_some_and(|d| d.open));
        // While the overlay shows, sample the frame's GPU time twice a second (whole-frame
        // timestamps; per-pass ones are only hints on Apple GPUs, D34).
        if self.debug.as_ref().is_some_and(|d| d.open)
            && self.gpu_sampled.elapsed() >= Duration::from_millis(500)
        {
            host.renderer.sample_gpu_time = true;
            self.gpu_sampled = Instant::now();
        }
        let debug = &self.debug;
        let paint = |encoder: &mut wgpu::CommandEncoder| {
            if let Some(debug) = debug {
                debug.paint(encoder, ui_view);
            }
        };
        host.renderer.render_into(
            gpu,
            &camera_view,
            seconds,
            output,
            Some(&paint),
            &mut self.stats.report,
        );
        if self.stats.report.gpu_frame_ms.is_some() {
            self.stats.gpu_frame_ms = self.stats.report.gpu_frame_ms;
        }
        &self.stats.report
    }
}

/// The minimap and portrait images and their UI texture ids (render targets sit below
/// `canopy_render::ui::FIRST_PACK_TEXTURE`).
pub(crate) const MINIMAP_PIXELS: u32 = 256;
pub(crate) const PORTRAIT_PIXELS: u32 = 256;
const MINIMAP_TEXTURE: u32 = 1;
const PORTRAIT_TEXTURE: u32 = 2;

/// What the renderer's world UI pass draws from what play shows.
pub(crate) fn world_ui_input(
    world_ui: &super::WorldUi,
    scale: f32,
    viewer: Option<u8>,
) -> canopy_scene::world_ui::WorldUiInput {
    use canopy_scene::world_ui::{
        AimMark, GroundMarker, HealthBars, PlacementMark, WorldUiInput, linear,
    };
    WorldUiInput {
        selected: world_ui.selected.clone(),
        hovered: world_ui.hovered,
        health: match world_ui.health {
            super::HealthBars::Default => HealthBars::Damaged,
            super::HealthBars::All => HealthBars::Always,
            super::HealthBars::Friendly => HealthBars::Friendly,
            super::HealthBars::Hostile => HealthBars::Hostile,
        },
        viewer,
        scale,
        markers: world_ui
            .markers
            .iter()
            .map(|(m, age)| {
                let [r, g, b] = m.kind.color();
                GroundMarker {
                    position: m.position,
                    radius: m.radius,
                    color: linear(u32::from_be_bytes([0, r, g, b])),
                    opacity: m.opacity(*age),
                }
            })
            .collect(),
        aim: world_ui.aim.map(|a| AimMark {
            origin: a.origin,
            point: a.point,
            radius: a.radius,
            line: a.line,
            range: a.range,
            valid: a.valid,
        }),
        placement: world_ui.ghost.as_ref().map(|g| PlacementMark {
            cells: [g.cells.min_x, g.cells.min_y, g.cells.max_x, g.cells.max_y],
            valid: g.problem.is_none(),
            entrance: g.entrance,
        }),
        tree: world_ui
            .tree
            .map(|r| [r.position[0], r.position[1], r.radius]),
        network: world_ui.network.clone(),
        deliveries: world_ui.deliveries,
        overlays: !world_ui.interface_hidden,
        ..WorldUiInput::default()
    }
}

/// The players' colours (linear, by slot) as the sRGB bytes the HUD shows.
pub(crate) fn palette_bytes(colors: &[[f32; 3]]) -> Vec<[u8; 3]> {
    colors
        .iter()
        .map(|c| c.map(|v| (canopy_colour::linear_to_srgb(f64::from(v)) * 255.0).round() as u8))
        .collect()
}

/// The ghost of the building being placed: its model at the snapped site, translucent,
/// in the owner's colour, or tinted toward red where the site looks invalid (old 70 %
/// toward `#f26960` at 0.48 opacity; the tint here reaches the team-coloured parts).
pub(crate) fn ghost_instance(
    content: &canopy_content::Content,
    presentation: &canopy_scene::live::Presentation,
    ghost: &super::placement::Ghost,
    definition: &str,
    terrain: &canopy_render::terrain::TerrainDesc,
    me: Option<u8>,
    colors: &[[f32; 3]],
) -> Option<canopy_render::actors::ActorInstance> {
    use canopy_render::camera::Ground;
    let d = content.definition(definition)?;
    let asset = content.look(d.id.as_str())?;
    let file = asset.file.as_deref()?;
    let model = presentation.models.iter().position(|m| m == file)? as u32;
    let scale = (asset.scale.unwrap_or(1.0) * d.model_scale.unwrap_or(1.0)) as f32;
    let [x, z] = ghost.center;
    let y = terrain.height(x, z).max(0.0);
    let rotation = glam::Quat::from_rotation_y((ghost.rotation as f32).to_radians());
    let transform = glam::Mat4::from_scale_rotation_translation(
        glam::Vec3::splat(scale),
        rotation,
        glam::Vec3::new(x, y, z),
    );
    let mut instance = canopy_render::actors::ActorInstance::rest(model, transform);
    // Translucent like the old ghost (0.48 opacity), not screen-doored.
    instance.tint = [1.0, 1.0, 1.0, 0.48];
    let own = me
        .and_then(|p| colors.get(usize::from(p)).copied())
        .unwrap_or([1.0; 3]);
    instance.owner_color = Some(if ghost.problem.is_some() {
        let red = [0.887, 0.141, 0.117];
        [0, 1, 2].map(|i| own[i] * 0.3 + red[i] * 0.7)
    } else {
        own
    });
    Some(instance)
}
