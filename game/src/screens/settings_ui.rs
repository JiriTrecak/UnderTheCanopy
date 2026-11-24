//! The settings dialog: graphics, audio, interface, keyboard shortcuts and the match
//! server, applied as they change and written when the dialog closes.
//!
//! The old game showed one stacked section with a collapsible shortcut list; with more
//! settings here, the dialog has tabs (review).

use super::{
    Ctx, Game, Input,
    flow::{Intent, Overlay, Screen},
    ui_host::UiHost,
    widgets,
};
use crate::settings::{
    CameraLens, Chord, GraphicsPreset, RESOLUTIONS, Settings, WindowMode,
    keys::{BindError, Entry},
};
use canopy_audio::Bus;
use canopy_ui::{Action, ActionKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Graphics,
    Audio,
    Interface,
    Gameplay,
    Keys,
    Network,
}

const TABS: [(Tab, &str, &str); 6] = [
    (Tab::Graphics, "tab-graphics", "graphics"),
    (Tab::Audio, "tab-audio", "audio"),
    (Tab::Interface, "tab-interface", "interface"),
    (Tab::Gameplay, "tab-gameplay", "gameplay"),
    (Tab::Keys, "tab-keys", "keys"),
    (Tab::Network, "tab-network", "network"),
];

/// The settings dialog's actions (`settings.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Done,
    Tab,
    Resolution,
    Preset,
    RenderScale,
    Shadows,
    Bloom,
    Vsync,
    Window,
    Volume,
    Mute,
    Name,
    HudLayout,
    HudScale,
    HealthBars,
    Camera,
    Scroll,
    DeliveryText,
    Tooltips,
    KeySearch,
    Key,
    KeyClear,
    KeysDefaults,
    Server,
    PlayerId,
    ServerDefault,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name.strip_prefix("settings.")? {
            "done" => Self::Done,
            "tab" => Self::Tab,
            "resolution" => Self::Resolution,
            "preset" => Self::Preset,
            "render-scale" => Self::RenderScale,
            "shadows" => Self::Shadows,
            "bloom" => Self::Bloom,
            "vsync" => Self::Vsync,
            "window" => Self::Window,
            "volume" => Self::Volume,
            "mute" => Self::Mute,
            "name" => Self::Name,
            "hud-layout" => Self::HudLayout,
            "hud-scale" => Self::HudScale,
            "health-bars" => Self::HealthBars,
            "camera" => Self::Camera,
            "scroll" => Self::Scroll,
            "delivery-text" => Self::DeliveryText,
            "tooltips" => Self::Tooltips,
            "key-search" => Self::KeySearch,
            "key" => Self::Key,
            "key-clear" => Self::KeyClear,
            "keys-defaults" => Self::KeysDefaults,
            "server" => Self::Server,
            "player-id" => Self::PlayerId,
            "server-default" => Self::ServerDefault,
            _ => return None,
        })
    }
}

/// What a settings change touches, for the app to apply.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Changed {
    pub graphics: bool,
    pub vsync: bool,
    pub window: bool,
    pub audio: bool,
    pub hud: bool,
    pub server: bool,
    pub any: bool,
}

#[derive(Default)]
pub struct SettingsUi {
    pub tab: Tab,
    /// The shortcut waiting for a key.
    pub capturing: Option<String>,
    pub message: String,
    /// The shortcut search (old "Find a shortcut"): entries whose name contains it.
    pub filter: String,
    /// Fields need their text pushed (opening the dialog).
    fresh: bool,
}

impl SettingsUi {
    /// The catalogue entries the keyboard list shows, by catalogue index.
    pub fn shown(&self, catalog: &[Entry]) -> Vec<usize> {
        let needle = self.filter.trim().to_lowercase();
        (0..catalog.len())
            .filter(|&i| needle.is_empty() || catalog[i].label.to_lowercase().contains(&needle))
            .collect()
    }
}

fn volume_id(bus: Option<Bus>) -> &'static str {
    match bus {
        None => "master",
        Some(Bus::Effects) => "effects",
        Some(Bus::Interface) => "interface",
        Some(Bus::Music) => "music",
        Some(Bus::Voice) => "voice",
    }
}

impl SettingsUi {
    pub fn opened(&mut self) {
        self.fresh = true;
        self.capturing = None;
        self.message.clear();
        self.filter.clear();
    }

    pub fn show(&mut self, host: &mut UiHost, settings: &Settings, catalog: &[Entry]) {
        let ui = &mut host.ui;
        for (tab, button, page) in TABS {
            widgets::checked(ui, &format!("settings/{button}"), self.tab == tab);
            widgets::visible(ui, &format!("settings/{page}"), self.tab == tab);
        }
        let g = &settings.graphics;
        let presets: Vec<String> = GraphicsPreset::ALL
            .iter()
            .map(|p| match p {
                GraphicsPreset::Auto => tr!(
                    "settings.preset-auto",
                    preset = &crate::text::tr(&format!(
                        "settings.preset-{}",
                        g.detected
                            .unwrap_or(canopy_render::Preset::High)
                            .label()
                            .to_lowercase()
                    ))
                ),
                GraphicsPreset::Custom => tr!("settings.preset-custom"),
                p => crate::text::tr(&format!(
                    "settings.preset-{}",
                    format!("{p:?}").to_lowercase()
                )),
            })
            .collect();
        let preset = GraphicsPreset::ALL
            .iter()
            .position(|p| *p == g.preset)
            .unwrap_or(0);
        widgets::options(ui, "settings/graphics/preset", &presets, preset);
        let mut resolutions = vec![tr!("settings.native")];
        resolutions.extend(RESOLUTIONS.iter().map(|[w, h]| format!("{w} × {h}")));
        let res = g
            .resolution
            .and_then(|r| RESOLUTIONS.iter().position(|x| *x == r))
            .map_or(0, |i| i + 1);
        widgets::options(ui, "settings/graphics/resolution", &resolutions, res);
        if let Some(n) = ui.find("settings/graphics/render-scale") {
            ui.set_value(n, (g.render_scale * 100.0).round());
        }
        widgets::text(
            ui,
            "settings/graphics/render-scale-value",
            &format!("{}%", (g.render_scale * 100.0).round()),
        );
        widgets::checked(ui, "settings/graphics/shadows", g.shadows);
        widgets::checked(ui, "settings/graphics/bloom", g.bloom);
        widgets::checked(ui, "settings/graphics/vsync", g.vsync);
        let modes: Vec<String> = WindowMode::ALL
            .iter()
            .map(|m| crate::text::tr(m.label()))
            .collect();
        let mode = WindowMode::ALL.iter().position(|m| *m == g.window);
        widgets::options(ui, "settings/graphics/window", &modes, mode.unwrap_or(0));
        let a = &settings.audio;
        for (bus, value) in [
            (None, a.master),
            (Some(Bus::Effects), a.effects),
            (Some(Bus::Interface), a.interface),
            (Some(Bus::Music), a.music),
            (Some(Bus::Voice), a.voice),
        ] {
            let id = volume_id(bus);
            if let Some(n) = ui.find(&format!("settings/audio/{id}")) {
                ui.set_value(n, (value * 100.0).round());
            }
            widgets::text(
                ui,
                &format!("settings/audio/{id}-value"),
                &format!("{}%", (value * 100.0).round()),
            );
        }
        widgets::checked(ui, "settings/audio/mute", a.mute_in_background);
        if let Some(n) = ui.find("settings/interface/hud-scale") {
            ui.set_value(n, settings.hud.scale as f32);
        }
        widgets::text(
            ui,
            "settings/interface/hud-scale-value",
            &format!("{}%", settings.hud.scale),
        );
        widgets::options(
            ui,
            "settings/interface/hud-layout",
            &[tr!("settings.hud-spread"), tr!("settings.hud-compact")],
            usize::from(settings.hud.layout == crate::settings::HudLayout::Compact),
        );
        widgets::checked(
            ui,
            "settings/interface/health-bars",
            settings.hud.always_show_health_bars,
        );
        widgets::checked(ui, "settings/interface/tooltips", settings.hud.tooltips);
        widgets::checked(
            ui,
            "settings/gameplay/delivery-text",
            settings.gameplay.delivery_text,
        );
        let lenses: Vec<String> = CameraLens::ALL
            .iter()
            .map(|l| crate::text::tr(l.label()))
            .collect();
        let lens = CameraLens::ALL
            .iter()
            .position(|l| *l == settings.gameplay.camera);
        widgets::options(ui, "settings/gameplay/camera", &lenses, lens.unwrap_or(0));
        for (id, factor) in [
            ("keyboard-scroll", settings.gameplay.keyboard_scroll),
            ("edge-scroll", settings.gameplay.edge_scroll),
        ] {
            let percent = (factor * 100.0).round();
            if let Some(n) = ui.find(&format!("settings/gameplay/{id}")) {
                ui.set_value(n, percent);
            }
            widgets::text(
                ui,
                &format!("settings/gameplay/{id}-value"),
                &format!("{percent}%"),
            );
        }
        if self.fresh {
            widgets::text(ui, "settings/interface/name", &settings.player_name);
            widgets::text(ui, "settings/keys/search", &self.filter);
            widgets::text(
                ui,
                "settings/network/server",
                settings.multiplayer.server.as_deref().unwrap_or(""),
            );
            widgets::text(
                ui,
                "settings/network/player-id",
                &settings.multiplayer.player_id,
            );
            self.fresh = false;
        }
        let server_note =
            match canopy_net::ServerAddress::resolve(settings.multiplayer.server.as_deref()) {
                Ok(address) => tr!(
                    "settings.server-note",
                    server = address.http("").trim_end_matches('/')
                ),
                Err(e) => tr!("settings.bad-server", error = &e.to_string()),
            };
        widgets::text(ui, "settings/network/server-note", &server_note);
        // Shortcuts.
        let conflicts = settings.keys.conflicts(catalog);
        if let Some(list) = ui.find("settings/keys/list") {
            let shown = self.shown(catalog);
            ui.set_count(list, shown.len());
            let mut group = "";
            for (i, entry) in shown.iter().map(|&c| &catalog[c]).enumerate() {
                let base = format!("settings/keys/list/{i}");
                let first = entry.group != group;
                group = entry.group;
                widgets::visible(ui, &format!("{base}/group"), first);
                if first {
                    widgets::text(
                        ui,
                        &format!("{base}/group"),
                        &crate::settings::keys::group_label(entry.group),
                    );
                }
                let clash = conflicts
                    .iter()
                    .any(|(a, b)| a.id == entry.id || b.id == entry.id);
                let name = if clash {
                    format!(
                        "{}  [color=#f5a07e]{}[/color]",
                        entry.label,
                        tr!("settings.shared-key")
                    )
                } else {
                    entry.label.clone()
                };
                widgets::text(ui, &format!("{base}/name"), &name);
                let capturing = self.capturing.as_deref() == Some(entry.id.as_str());
                let key = if capturing {
                    tr!("settings.press-a-key")
                } else {
                    settings
                        .keys
                        .chord(catalog, &entry.id)
                        .map_or_else(|| tr!("settings.unbound"), Chord::label)
                };
                widgets::text(ui, &format!("{base}/key"), &key);
                widgets::checked(ui, &format!("{base}/key"), capturing);
            }
        }
        widgets::text(ui, "settings/keys/message", &self.message);
        widgets::visible(ui, "settings/keys/message", !self.message.is_empty());
    }

    /// A key pressed while capturing; `true` when it was taken.
    pub fn capture(
        &mut self,
        settings: &mut Settings,
        catalog: &[Entry],
        chord: Option<Chord>,
    ) -> bool {
        let Some(id) = self.capturing.take() else {
            return false;
        };
        let Some(chord) = chord else {
            self.message = BindError::Unsupported.to_string();
            return true;
        };
        if chord.code == "Escape" && !chord.ctrl && !chord.alt && !chord.shift && !chord.meta {
            self.message.clear();
            return true;
        }
        match settings.keys.bind(catalog, &id, chord) {
            Ok(()) => self.message = tr!("settings.shortcut-saved"),
            Err(e) => self.message = e.message(),
        }
        true
    }

    /// Applies a settings action. Returns what changed.
    pub fn act(
        &mut self,
        act: Act,
        action: &Action,
        settings: &mut Settings,
        catalog: &[Entry],
    ) -> Changed {
        let mut c = Changed::default();
        let value = |kind: &ActionKind| match kind {
            ActionKind::Value(v) => Some(*v),
            _ => None,
        };
        let toggled = |kind: &ActionKind| match kind {
            ActionKind::Toggled(v) => Some(*v),
            _ => None,
        };
        let selected = |kind: &ActionKind| match kind {
            ActionKind::Selected(i) => Some(*i),
            _ => None,
        };
        let text = |kind: &ActionKind| match kind {
            ActionKind::TextChanged(t) | ActionKind::Submitted(t) => Some(t.clone()),
            _ => None,
        };
        let path = action.path.as_deref().unwrap_or("");
        match act {
            Act::Done => return c,
            Act::Tab => {
                if let Some((tab, ..)) = TABS.iter().find(|(_, button, _)| path.ends_with(button)) {
                    self.tab = *tab;
                    self.capturing = None;
                }
            }
            Act::Resolution => {
                if let Some(i) = selected(&action.kind) {
                    settings.graphics.resolution =
                        i.checked_sub(1).and_then(|i| RESOLUTIONS.get(i).copied());
                    c.graphics = true;
                }
            }
            Act::Preset => {
                if let Some(p) = selected(&action.kind).and_then(|i| GraphicsPreset::ALL.get(i)) {
                    settings.graphics.set_preset(*p);
                    c.graphics = true;
                }
            }
            // Changing what a preset sets makes the settings custom (D42).
            Act::RenderScale => {
                if let Some(v) = value(&action.kind) {
                    settings.graphics.preset = GraphicsPreset::Custom;
                    settings.graphics.render_scale = (v / 100.0).clamp(0.5, 1.0);
                    c.graphics = true;
                }
            }
            Act::Shadows | Act::Bloom => {
                if let Some(on) = toggled(&action.kind) {
                    if act == Act::Shadows {
                        // Shadows are not part of a preset.
                        settings.graphics.shadows = on;
                    } else {
                        settings.graphics.preset = GraphicsPreset::Custom;
                        settings.graphics.bloom = on;
                    }
                    c.graphics = true;
                }
            }
            Act::Vsync => {
                if let Some(on) = toggled(&action.kind) {
                    settings.graphics.vsync = on;
                    c.vsync = true;
                }
            }
            Act::Window => {
                if let Some(i) = selected(&action.kind) {
                    settings.graphics.window = WindowMode::ALL.get(i).copied().unwrap_or_default();
                    c.window = true;
                }
            }
            Act::Volume => {
                if let Some(v) = value(&action.kind) {
                    let v = (v / 100.0).clamp(0.0, 1.0);
                    let a = &mut settings.audio;
                    if path.ends_with("master") {
                        a.master = v;
                    } else if path.ends_with("effects") {
                        a.set_bus(Bus::Effects, v);
                    } else if path.ends_with("interface") {
                        a.set_bus(Bus::Interface, v);
                    } else if path.ends_with("music") {
                        a.set_bus(Bus::Music, v);
                    } else if path.ends_with("voice") {
                        a.set_bus(Bus::Voice, v);
                    }
                    c.audio = true;
                }
            }
            Act::Mute => {
                if let Some(on) = toggled(&action.kind) {
                    settings.audio.mute_in_background = on;
                    c.audio = true;
                }
            }
            Act::Name => {
                if let Some(t) = text(&action.kind) {
                    settings.player_name = t.chars().take(crate::settings::MAX_NAME).collect();
                }
            }
            Act::HudLayout => {
                if let Some(i) = selected(&action.kind) {
                    settings.hud.layout = if i == 1 {
                        crate::settings::HudLayout::Compact
                    } else {
                        crate::settings::HudLayout::Spread
                    };
                    c.hud = true;
                }
            }
            Act::HudScale => {
                if let Some(v) = value(&action.kind) {
                    settings.hud.scale = v.round().clamp(30.0, 100.0) as u32;
                    c.hud = true;
                }
            }
            Act::HealthBars => {
                if let Some(on) = toggled(&action.kind) {
                    settings.hud.always_show_health_bars = on;
                    c.hud = true;
                }
            }
            Act::Camera => {
                if let Some(lens) = selected(&action.kind).and_then(|i| CameraLens::ALL.get(i)) {
                    settings.gameplay.camera = *lens;
                }
            }
            Act::Scroll => {
                if let Some(v) = value(&action.kind) {
                    let (lo, hi) = canopy_render::camera::SCROLL_FACTOR_RANGE;
                    let factor = (v / 100.0).clamp(lo, hi);
                    if path.ends_with("edge-scroll") {
                        settings.gameplay.edge_scroll = factor;
                    } else if path.ends_with("keyboard-scroll") {
                        settings.gameplay.keyboard_scroll = factor;
                    }
                }
            }
            Act::DeliveryText => {
                if let Some(on) = toggled(&action.kind) {
                    settings.gameplay.delivery_text = on;
                }
            }
            Act::Tooltips => {
                if let Some(on) = toggled(&action.kind) {
                    settings.hud.tooltips = on;
                    c.hud = true;
                }
            }
            Act::KeySearch => {
                if let Some(t) = text(&action.kind) {
                    self.filter = t;
                }
                return c;
            }
            Act::Key => {
                let shown = self.shown(catalog);
                if let Some(entry) = action
                    .index
                    .and_then(|i| shown.get(i))
                    .map(|&c| &catalog[c])
                {
                    self.capturing = Some(entry.id.clone());
                    self.message.clear();
                }
            }
            Act::KeyClear => {
                let shown = self.shown(catalog);
                if let Some(entry) = action
                    .index
                    .and_then(|i| shown.get(i))
                    .map(|&c| &catalog[c])
                {
                    settings.keys.clear(catalog, &entry.id);
                    self.capturing = None;
                }
            }
            Act::KeysDefaults => {
                settings.keys.restore_defaults();
                self.capturing = None;
                self.message = tr!("settings.defaults-restored");
            }
            Act::Server => {
                if let Some(t) = text(&action.kind) {
                    let t = t.trim();
                    settings.multiplayer.server = (!t.is_empty()).then(|| t.to_string());
                    c.server = true;
                }
            }
            Act::PlayerId => {
                if let Some(t) = text(&action.kind) {
                    let id = crate::settings::clean_player_id(&t);
                    if !id.is_empty() {
                        settings.multiplayer.player_id = id;
                    }
                }
            }
            Act::ServerDefault => {
                settings.multiplayer.server = None;
                self.fresh = true;
                c.server = true;
            }
        }
        c.any = true;
        c
    }
}

impl Game {
    pub(super) fn settings_act(&mut self, act: Act, input: &Input<'_>, ctx: &mut Ctx<'_>) {
        if act == Act::Done {
            if input.clicked {
                self.close_settings();
            }
            return;
        }
        let changed = self
            .settings_ui
            .act(act, input.action, &mut self.settings, &self.catalog);
        if changed.any || act == Act::Name {
            self.settings_dirty = true;
        }
        self.apply_settings(ctx, changed);
    }

    /// Writes the settings when they changed.
    pub(super) fn save_settings(&mut self) {
        if self.settings_dirty {
            match self.settings.save(&self.paths.settings_file()) {
                Ok(()) => self.settings_dirty = false,
                Err(error) => tracing::warn!(%error, "cannot save settings"),
            }
        }
    }

    pub(super) fn open_settings(&mut self) {
        self.settings_ui.opened();
        self.apply(Intent::Show(Overlay::Settings));
    }

    /// Escape or Done: a shortcut being rebound stops first; then the settings are written.
    pub(super) fn close_settings(&mut self) {
        if self.settings_ui.capturing.take().is_some() {
            return;
        }
        self.save_settings();
        self.apply(Intent::Back);
    }

    /// Applies changed settings to the renderer, window, audio and HUD.
    pub(super) fn apply_settings(&mut self, ctx: &mut Ctx<'_>, changed: Changed) {
        let g = &self.settings.graphics;
        if changed.graphics {
            ctx.renderer.set_quality(ctx.gpu, g.quality(ctx.size));
            ctx.renderer.shadows = g.shadows;
        }
        if changed.vsync {
            self.requests.vsync = Some(g.vsync);
        }
        if changed.window
            && let Some(window) = ctx.window
        {
            window.set_fullscreen(crate::app::fullscreen(g.window, window.current_monitor()));
        }
        if changed.audio {
            self.audio.apply_settings(self.settings.audio);
        }
        if changed.hud {
            self.apply_hud();
        }
        if changed.server && matches!(self.flow.screen(), Screen::Multiplayer) {
            self.mp.open(self.settings.multiplayer.server.as_deref());
        }
    }

    /// The HUD size and layout settings on the in-match HUD (`hud.json`'s dock).
    pub(super) fn apply_hud(&mut self) {
        let width = self.hud_width;
        if let Some(dock) = self.host.ui.find("hud/dock") {
            self.host
                .ui
                .set_scale(dock, Some(self.settings.hud.dock_scale(width)));
        }
    }
}
