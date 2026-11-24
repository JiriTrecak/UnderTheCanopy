//! `canopy shot --play [--input <script>]`: a match captured offscreen with the HUD, from
//! player 1's seat (or `--observe` for the spectator HUD), after a scripted input sequence
//! — deterministic captures of the in-match interface for review.
//!
//! The [`Rig`] is the game's own match ([`InMatch`], stepped here instead of on the
//! simulation thread, on a clock the rig sets) with the renderer and the interface around
//! it, so a capture shows what the game shows; `tools::scene_preview` draws whole mission
//! scenes with it.
//!
//! The script is `;`-separated steps, positions in pixels of the capture:
//!
//! | Step | Does |
//! |---|---|
//! | `select:<text>` | selects the own entities whose definition id contains `<text>` |
//! | `focus:<text>` | selects the first such entity |
//! | `inspect:<text>` | selects the first visible entity of anyone whose definition id contains `<text>` |
//! | `cmd:<id>` | presses the command `<id>` of the card (`build:<definition>`, `attack`) |
//! | `key:<name>` | presses a key as the content writes them (`R`, `Shift+R`, `Ctrl+1`, `F1`) |
//! | `shift[:off]` | holds Shift for the steps after it |
//! | `press:<path>[=<action>]` | presses a node of the map's own interface, its layout action given (`stats/toggle=toggle:stats/board`); a list entry by its number (`pick/panel/heroes/3=select`) |
//! | `hud:<path>=<action>` · `rhud:<path>=<action>` | left- or right-clicks a node of the game's HUD (`hud:hud/shop/wares/3=shop-ware`) |
//! | `move:x,y` · `click:x,y` · `rclick:x,y` · `drag:x0,y0,x1,y1` · `hold-drag:…` | the pointer |
//! | `world:x,z[,h]` · `rworld:x,z[,h]` · `lworld:x,z[,h]` | moves the pointer over a ground point (cells), or `h` above it, and right- or left-clicks it |
//! | `target:<text>` | left-clicks the visible unit of another player whose definition id contains `<text>`, the one nearest the selection (a spell's target) |
//! | `snap:<name>` | saves the picture as it is now beside the output, as `<output>-<name>.png` |
//! | `ping:x,z` | pings a ground point (cells) for the seat's team |
//! | `fund:<item>,<amount>` | sets the seat's stock of `<item>` |
//! | `xp:<text>,<amount>` | experience for the own heroes whose definition id contains `<text>` |
//! | `fall:<text>` | the own hero whose definition id contains `<text>` falls (dies) |
//! | `revive:<text>` | selects the first finished own building that revives and revives that fallen hero |
//! | `look:x,z` · `look-selection` | the camera |
//! | `ticks:n` | simulates `n` ticks (commands sent so far apply) |
//! | `chat:<text>` | says a line |
//! | `network[:off]` | shows the power network on the ground, as the debug overlay does (D66) |
//! | `destroy:<text>` | destroys the own buildings whose definition id contains `<text>` |

use crate::{
    options::Options,
    paths::Paths,
    play::{
        card::{CommandId, verb},
        input::{Button, Input, Mods},
        run::{Host, InMatch, Start},
    },
    screens::match_ui::MissionHud,
    world::{self, MatchSpec},
};
use anyhow::{Context, Result, bail};
use canopy_render::{
    DeviceOptions, Gpu, Renderer,
    capture::{CAPTURE_FORMAT, Capture},
};
use canopy_ui::{FontSources, Ui, UiConfig};
use glam::{Vec2, Vec3};
use std::{path::Path, time::Duration};

/// How long each step of an input script lasts on the rig's clock.
const STEP: Duration = Duration::from_millis(120);
/// The frames a picture settles over before it is taken (the HUD's images load, a
/// cinematic's lens blends in), and each one's time.
const SETTLE_FRAMES: u32 = 30;
const SETTLE_FRAME: Duration = Duration::from_micros(16_667);

fn pair(text: &str) -> Result<Vec<f32>> {
    text.split(',')
        .map(|v| v.trim().parse::<f32>().map_err(anyhow::Error::from))
        .collect()
}

pub fn run(
    options: &Options,
    paths: &Paths,
    out: &Path,
    size: [u32; 2],
    observe: bool,
    script: &str,
) -> Result<()> {
    let map = options.map.as_deref().context("shot needs --map")?;
    let mut rig = Rig::new(options, paths, map, size, observe, None)?;
    while rig.tick() < options.tick {
        rig.step()?;
    }
    // Autoplay's camera follows its action, as in the game.
    if options.camera.is_none()
        && let Some([x, z]) = rig.game.sim().live().autoplay.and_then(|a| a.focus)
    {
        rig.look_at(x, z);
    }
    rig.snaps = Some(out.to_path_buf());
    rig.input(script)?;
    let pixels = rig.render(true)?;
    if std::env::var_os("CANOPY_SHOT_HUD").is_some()
        && let Some(texture) = rig.renderer.minimap_texture()
    {
        let image = Capture::new(&rig.gpu.device, 256, 256);
        let mut encoder = rig.gpu.device.create_command_encoder(&Default::default());
        image.copy_from(&mut encoder, texture);
        rig.gpu.queue.submit([encoder.finish()]);
        let rgba = image.read(&rig.gpu.device)?;
        image::save_buffer(
            out.with_extension("minimap.png"),
            &rgba,
            256,
            256,
            image::ExtendedColorType::Rgba8,
        )?;
    }
    rig.save(out, &pixels)?;
    println!(
        "{}: {map} tick {} · selected {:?} · sent {:?}",
        out.display(),
        rig.tick(),
        rig.game.play.selection.ids(),
        rig.game
            .play
            .sent
            .iter()
            .map(|(_, a)| a)
            .collect::<Vec<_>>()
    );
    Ok(())
}

/// The game's match drawn offscreen on this thread, with the renderer and the interface.
pub struct Rig {
    pub gpu: Gpu,
    pub renderer: Renderer,
    ui: Ui,
    audio: canopy_audio::Audio,
    pub game: InMatch,
    /// The letterbox, lines and objectives over a mission, as the screens show them.
    mission_hud: MissionHud,
    pub size: [u32; 2],
    /// Where `snap:` steps save their pictures (the shot's output).
    pub snaps: Option<std::path::PathBuf>,
}

impl Rig {
    /// Loads `map` and starts its match: player 1's seat, or the spectator's (`observe`).
    /// `exploration` overrides what the map lets the players know at the start.
    pub fn new(
        options: &Options,
        paths: &Paths,
        map: &str,
        size: [u32; 2],
        observe: bool,
        exploration: Option<canopy_content::map::Exploration>,
    ) -> Result<Self> {
        let gpu = Gpu::headless(DeviceOptions::default())?.context("no GPU adapter")?;
        let me = (!observe).then_some(0u8);
        let (loaded, game) = world::load(
            paths,
            &MatchSpec {
                hour: options.hour,
                players: options.players,
                colors: options.colors.clone(),
                races: options.races.clone(),
                biome: options.biome.as_deref(),
                atmosphere: options.atmosphere.as_deref(),
                water: options.water.as_deref(),
                human: me,
                exploration,
                autoplay: options.autoplay,
                ..MatchSpec::new(map)
            },
        )?;
        let objectives = game
            .world
            .mission()
            .map(|m| m.script.objectives().to_vec())
            .unwrap_or_default();
        let mut renderer = Renderer::new(&gpu, CAPTURE_FORMAT, size, loaded.environment.clone());
        renderer.set_quality(&gpu, options.quality);
        let mut config = UiConfig::load(&paths.ui_config())?;
        crate::text::localize(&mut config, &paths.data);
        let mut ui = Ui::new(
            config,
            FontSources {
                bundled: Vec::new(),
                system: true,
            },
        )?;
        ui.set_viewport(size[0], size[1], 1.0);
        let layer = renderer.ui_mut(&gpu);
        for (name, asset) in ui
            .theme_images()
            .map(|(n, a)| (n.to_owned(), a.to_owned()))
            .collect::<Vec<_>>()
        {
            if let Ok(desc) = layer.load_pack_image(&gpu, &loaded.pack, &asset) {
                ui.register_image(&name, desc);
            }
        }
        let mut audio = canopy_audio::Audio::silent(Default::default());
        let mut game = InMatch::start_stepped(
            &gpu,
            &mut renderer,
            &mut ui,
            &mut audio,
            loaded,
            game,
            Start {
                me,
                tick: 0,
                camera: options.camera.and_then(|c| c.pose()),
                ready: None,
                groups: None,
                name: None,
                chat_server: false,
            },
        )?;
        if let Some(fov) = options.fov {
            game.set_lens(canopy_render::camera::Lens::framed(fov));
        }
        game.advance_clock(Duration::from_secs_f32(options.time.max(0.0)));
        let mut rig = Self {
            gpu,
            renderer,
            ui,
            audio,
            game,
            mission_hud: MissionHud::new(objectives),
            size,
            snaps: None,
        };
        rig.frame();
        Ok(rig)
    }

    /// The newest tick simulated.
    pub fn tick(&self) -> u32 {
        self.world().tick()
    }

    fn stepped(&mut self) -> &mut crate::sim::Stepped {
        self.game.stepped().expect("the rig steps its match")
    }

    /// The world the rig steps.
    pub fn world(&self) -> &canopy_sim::World {
        match self.game.sim() {
            crate::sim::Feed::Stepped(s) => s.world(),
            crate::sim::Feed::Thread(_) => unreachable!("the rig steps its match"),
        }
    }

    /// The world to edit (a scene preview stages it; the cheats).
    pub fn world_mut(&mut self) -> &mut canopy_sim::World {
        self.stepped().world_mut()
    }

    /// Simulates one tick (commands sent so far apply) and draws a frame of it a tick's
    /// time later, as the window's frames show every tick while the match runs.
    pub fn step(&mut self) -> Result<()> {
        if !self.stepped().step() {
            bail!("the local session stopped at tick {}", self.tick());
        }
        self.game.advance_clock(crate::sim::TICK);
        self.frame();
        Ok(())
    }

    /// Points the game's camera at a ground point (cells), as the player would.
    pub fn look_at(&mut self, x: f32, z: f32) {
        self.game.look_at(x, z);
    }

    /// One frame of the match and the interface over it, as the window draws it.
    fn frame(&mut self) {
        let mut host = Host {
            window: None,
            gpu: &self.gpu,
            renderer: &mut self.renderer,
            ui: &mut self.ui,
            audio: &mut self.audio,
            size: self.size,
            scale: 1.0,
        };
        self.game.update(&mut host, true);
        let newest = self.game.live().newest().cloned();
        let mission = newest.as_ref().and_then(|s| s.view.mission.clone());
        let tick = newest.as_ref().map_or(0, |s| s.view.tick);
        let decided = newest.as_ref().is_some_and(|s| s.view.outcome.is_some());
        let hud_top = self
            .ui
            .find("hud/dock")
            .and_then(|d| self.ui.rect(d))
            .map(|r| r.y);
        let (loaded, content) = self.game.loaded();
        let icon = mission
            .as_ref()
            .and_then(|m| m.dialogue.as_ref())
            .and_then(|d| content.definition(d.portrait.as_str()))
            .and_then(|def| crate::screens::widgets::content_image(content, def.icon.as_str()))
            .and_then(|name| {
                let desc = self
                    .renderer
                    .ui_mut(&self.gpu)
                    .load_pack_image(&self.gpu, &loaded.pack, &name)
                    .ok()?;
                self.ui.register_image(&name, desc);
                Some(self.ui.image_key(&name))
            });
        let hud = &mut self.mission_hud;
        hud.hud_top = hud_top;
        hud.shown = self.game.shown_tick();
        hud.live_speaker = self.game.live_speaker;
        hud.autoplay = self.game.sim().live().autoplay;
        hud.present(
            &mut self.ui,
            icon,
            mission.as_ref(),
            tick,
            decided,
            1.0 / 60.0,
            self.size[1] as f32,
        );
        self.ui.frame(self.game.seconds());
        let actions = self.ui.take_actions();
        self.game.act(&mut self.ui, actions);
    }

    /// Runs an input script (the module's table).
    pub fn input(&mut self, script: &str) -> Result<()> {
        let mut mods = Mods::default();
        for raw in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (verb, arg) = raw.split_once(':').unwrap_or((raw, ""));
            self.input_step(verb, arg, &mut mods)?;
            self.game.advance_clock(STEP);
            self.frame();
        }
        Ok(())
    }

    /// The ids of the own (or, with `anyone`, any visible) living entities whose
    /// definition id contains `text`.
    fn matching(
        &self,
        text: &str,
        anyone: bool,
        keep: impl Fn(&canopy_sim::view::EntityView) -> bool,
    ) -> Vec<u32> {
        let k = self.game.play.knowledge();
        k.view
            .entities
            .iter()
            .filter(|e| !e.remembered && (anyone || (k.own(e) && k.alive(e))))
            .filter(|e| keep(e) && k.def(e).id.as_str().contains(text))
            .map(|e| e.id().0)
            .collect()
    }

    /// A UI action as a click on the node at `path` makes it.
    fn click_action(path: &str, name: &str, button: canopy_ui::PointerButton) -> canopy_ui::Action {
        canopy_ui::Action {
            node: None,
            path: Some(path.into()),
            name: Some(name.into()),
            // A list entry's path ends in its number (`pick/panel/heroes/3`).
            index: path.rsplit('/').find_map(|n| n.parse().ok()),
            kind: canopy_ui::ActionKind::Click {
                button,
                count: 1,
                modifiers: Default::default(),
            },
        }
    }

    /// Moves the pointer over a ground point (cells, `lift` metres above it).
    fn point_at(&mut self, x: f32, z: f32, lift: f32) -> Result<()> {
        let terrain = self.game.loaded().0.scene.terrain();
        let y = canopy_render::camera::Ground::height(terrain, x, z) + lift;
        let (at, _) = self
            .game
            .screen()
            .context("no frame yet")?
            .project(Vec3::new(x, y, z))
            .context("off screen")?;
        self.game.input(&Input::PointerMoved(at));
        Ok(())
    }

    fn click(&mut self, button: Button) {
        for pressed in [true, false] {
            self.game.input(&Input::Button { button, pressed });
        }
    }

    fn input_step(&mut self, verb: &str, arg: &str, mods: &mut Mods) -> Result<()> {
        match verb {
            "select" | "focus" => {
                let mut ids = self.matching(arg, false, |_| true);
                if verb == "focus" {
                    ids.truncate(1);
                }
                self.game.play.select(ids, None);
            }
            // Any visible entity by its definition, one's own or not (a shop, a creep).
            "inspect" => {
                let mut ids = self.matching(arg, true, |_| true);
                ids.truncate(1);
                self.game.play.select(ids, None);
            }
            "cmd" => self
                .game
                .play
                .activate_id(&CommandId::parse(arg), mods.shift),
            "press" => {
                let (path, name) = arg.split_once('=').unwrap_or((arg, "press"));
                if !self.game.owns_ui(path) {
                    bail!("{path} is no node of the map's interface");
                }
                let action = Self::click_action(path, name, canopy_ui::PointerButton::Primary);
                self.game.act(&mut self.ui, vec![action]);
            }
            "hud" | "rhud" => {
                let (path, name) = arg.split_once('=').context("hud:<path>=<action>")?;
                let button = if verb == "hud" {
                    canopy_ui::PointerButton::Primary
                } else {
                    canopy_ui::PointerButton::Secondary
                };
                let action = Self::click_action(path, name, button);
                self.game.act(&mut self.ui, vec![action]);
            }
            "key" => {
                let mut m = Mods::default();
                let mut key = arg;
                while let Some((modifier, rest)) = key.split_once('+') {
                    match modifier {
                        "Shift" => m.shift = true,
                        "Ctrl" => m.ctrl = true,
                        "Alt" => m.alt = true,
                        other => bail!("unknown modifier {other}"),
                    }
                    key = rest;
                }
                // Keys as the content writes them (`A`, `1`, `Esc`, `F2`).
                let code = crate::settings::keys::authored(key)
                    .and_then(|c| crate::settings::keys::bindable(&c.code))
                    .with_context(|| format!("unknown key {key}"))?;
                self.game.input(&Input::Modifiers(m));
                for pressed in [true, false] {
                    self.game.input(&Input::Key {
                        key: code,
                        pressed,
                        repeat: false,
                    });
                }
                self.game.input(&Input::Modifiers(*mods));
            }
            "shift" => {
                mods.shift = arg != "off";
                self.game.input(&Input::Modifiers(*mods));
            }
            "move" | "click" | "rclick" => {
                let p = pair(arg)?;
                self.game.input(&Input::PointerMoved(Vec2::new(p[0], p[1])));
                match verb {
                    "click" => self.click(Button::Left),
                    "rclick" => self.click(Button::Right),
                    _ => {}
                }
            }
            "world" | "rworld" | "lworld" => {
                let p = pair(arg)?;
                self.point_at(p[0], p[1], p.get(2).copied().unwrap_or(0.0))?;
                match verb {
                    "rworld" => self.click(Button::Right),
                    "lworld" => self.click(Button::Left),
                    _ => {}
                }
            }
            "target" => {
                let k = self.game.play.knowledge().clone();
                let from = self
                    .game
                    .play
                    .selection
                    .ids()
                    .iter()
                    .filter_map(|&id| k.entity(id))
                    .map(|e| k.position(e))
                    .next()
                    .unwrap_or([0.0, 0.0]);
                let distance = |p: [f32; 2]| (p[0] - from[0]).powi(2) + (p[1] - from[1]).powi(2);
                let p = k
                    .view
                    .entities
                    .iter()
                    .filter(|e| !e.remembered && !k.own(e) && k.alive(e) && k.is_unit(e))
                    .filter(|e| k.def(e).id.as_str().contains(arg))
                    .map(|e| k.position(e))
                    .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
                    .with_context(|| format!("no visible unit {arg}"))?;
                self.point_at(p[0], p[1], 0.8)?;
                self.click(Button::Left);
            }
            "snap" => {
                let out = self.snaps.clone().context("snap needs a shot's output")?;
                let stem = out.file_stem().unwrap_or_default().to_string_lossy();
                let path = out.with_file_name(format!("{stem}-{arg}.png"));
                let pixels = self.render(false)?;
                self.save(&path, &pixels)?;
            }
            "drag" | "hold-drag" => {
                let p = pair(arg)?;
                self.game.input(&Input::PointerMoved(Vec2::new(p[0], p[1])));
                self.game.input(&Input::Button {
                    button: Button::Left,
                    pressed: true,
                });
                self.game.input(&Input::PointerMoved(Vec2::new(p[2], p[3])));
                if verb == "drag" {
                    self.game.input(&Input::Button {
                        button: Button::Left,
                        pressed: false,
                    });
                }
            }
            "look" => {
                let p = pair(arg)?;
                self.look_at(p[0], p[1]);
            }
            "look-selection" => {
                let k = self.game.play.knowledge().clone();
                if let Some(p) = self
                    .game
                    .play
                    .selection
                    .ids()
                    .iter()
                    .filter_map(|&id| k.entity(id))
                    .map(|e| k.position(e))
                    .next()
                {
                    self.look_at(p[0], p[1]);
                }
            }
            "ticks" => {
                let n: u32 = arg.parse().context("ticks:n")?;
                for _ in 0..n {
                    self.step()?;
                }
            }
            "chat" => self.game.play.say(arg),
            "network" => self.game.play.show_network = arg != "off",
            "destroy" => {
                let k = self.game.play.knowledge().clone();
                let targets = self.matching(arg, false, |e| k.is_building(e));
                let targets = targets.into_iter().map(canopy_sim::entity::EntityId);
                super::cheats::kill(self.world_mut(), targets);
                self.step()?;
            }
            "ping" => {
                let p = pair(arg)?;
                self.game.play.ping(p[0], p[1]);
            }
            "fund" => {
                let (item, amount) = arg.split_once(',').context("fund:<item>,<amount>")?;
                let id = canopy_content::Id::new(item).map_err(anyhow::Error::msg)?;
                let amount: u32 = amount.parse().context("an amount")?;
                let owner = self.game.play.knowledge().owner().context("a seat")?;
                super::cheats::fund(self.world_mut(), owner, id, amount);
                self.step()?;
            }
            "xp" => {
                let (fragment, amount) = arg.split_once(',').context("xp:<hero>,<amount>")?;
                let amount: u32 = amount.parse().context("an amount")?;
                let k = self.game.play.knowledge().clone();
                for id in self.matching(fragment, false, |e| k.def(e).is_hero()) {
                    let hero = canopy_sim::entity::EntityId(id);
                    super::cheats::grant_experience(self.world_mut(), hero, amount);
                }
                self.step()?;
            }
            "fall" => {
                let k = self.game.play.knowledge().clone();
                for id in self.matching(arg, false, |e| k.def(e).is_hero()) {
                    super::cheats::fell_hero(self.world_mut(), canopy_sim::entity::EntityId(id));
                }
                self.step()?;
            }
            "revive" => {
                let k = self.game.play.knowledge().clone();
                let hero = k
                    .view
                    .battle
                    .fallen
                    .iter()
                    .map(|id| id.0)
                    .find(|&id| {
                        k.entity(id)
                            .is_some_and(|e| k.def(e).id.as_str().contains(arg))
                    })
                    .context("a fallen hero")?;
                let building = k
                    .view
                    .entities
                    .iter()
                    .find(|e| {
                        k.own(e)
                            && e.public.construction.is_none()
                            && k.def(e).behaviors.revival.is_some()
                    })
                    .context("a finished building that revives")?
                    .id()
                    .0;
                self.game.play.select(vec![building], None);
                self.game
                    .play
                    .activate_id(&CommandId::of(verb::REVIVE, hero), false);
            }
            other => bail!("unknown step {other}"),
        }
        Ok(())
    }

    /// Draws the newest tick as the window would, after the frames that settle it (a
    /// scene's camera and lens, the HUD's images), and returns the picture's RGBA pixels.
    /// `timing` measures and prints what a frame of the match's interface costs.
    pub fn render(&mut self, timing: bool) -> Result<Vec<u8>> {
        for _ in 0..SETTLE_FRAMES {
            self.game.advance_clock(SETTLE_FRAME);
            self.frame();
        }
        if timing {
            // What a frame of the controller, the HUD's binding and its paint costs
            // (steady state).
            let started = std::time::Instant::now();
            for _ in 0..100 {
                self.frame();
            }
            println!(
                "  hud: update + bind + paint {:.3} ms per frame",
                started.elapsed().as_secs_f64() * 10.0
            );
        }
        self.report_ghost();
        // Atlas uploads are incremental and only this frame reaches the GPU.
        self.ui.reset_glyph_atlas();
        let mut list = self.ui.frame(self.game.seconds()).clone();
        self.game.decorate(&mut list);
        let capture = Capture::new(&self.gpu.device, self.size[0], self.size[1]);
        self.renderer.ui_mut(&self.gpu).submit(&self.gpu, &list);
        let mut host = Host {
            window: None,
            gpu: &self.gpu,
            renderer: &mut self.renderer,
            ui: &mut self.ui,
            audio: &mut self.audio,
            size: self.size,
            scale: 1.0,
        };
        self.game.render(&mut host, &capture.view, &capture.ui_view);
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        capture.copy(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);
        self.gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        capture.read(&self.gpu.device)
    }

    /// How the simulation judges the placement ghost's site (it knows everything), beside
    /// the ghost's own verdict.
    fn report_ghost(&mut self) {
        let (Some(ghost), crate::play::Mode::Place { placement, .. }) =
            (self.game.play.ghost(), self.game.play.mode.clone())
        else {
            return;
        };
        let verdict = self.world_mut().can_build(
            canopy_content::placement::Owner::Player(0),
            &placement.definition,
            &ghost.point,
            placement
                .actors
                .first()
                .map(|&a| canopy_sim::entity::EntityId(a)),
            placement.rotation,
        );
        println!(
            "placement at {:?}: ghost {:?}, simulation {:?}",
            ghost.point, ghost.problem, verdict
        );
    }

    /// Writes a picture [`Rig::render`] returned to `out` (a PNG).
    pub fn save(&self, out: &Path, pixels: &[u8]) -> Result<()> {
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        image::save_buffer(
            out,
            pixels,
            self.size[0],
            self.size[1],
            image::ExtendedColorType::Rgba8,
        )
        .with_context(|| out.display().to_string())
    }
}
