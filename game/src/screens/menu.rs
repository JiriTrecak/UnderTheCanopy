//! The main menu (`layouts/main-menu.json`): its six entries and the music switcher, and
//! the drifting pollen motes and slow light shafts over the forest art. Effect positions
//! use a virtual 3840 × 2160 canvas mapped through the background's cover fit. The
//! release plaque beside it is `releases.rs`'s.

use super::{Game, Input, flow::Intent, flow::Screen, ui_host::UiHost};
use std::time::Instant;

/// The main menu's actions (`menu.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Campaign,
    Skirmish,
    Multiplayer,
    Load,
    Settings,
    Feedback,
    MusicPrevious,
    MusicNext,
    Editor,
    Exit,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "menu.campaign" => Self::Campaign,
            "menu.skirmish" => Self::Skirmish,
            "menu.multiplayer" => Self::Multiplayer,
            "menu.load" => Self::Load,
            "menu.settings" => Self::Settings,
            "menu.feedback" => Self::Feedback,
            "menu.music-prev" => Self::MusicPrevious,
            "menu.music-next" => Self::MusicNext,
            "menu.editor" => Self::Editor,
            "menu.exit" => Self::Exit,
            _ => return None,
        })
    }
}

impl Game {
    pub(super) fn menu_act(&mut self, act: Act, input: &Input<'_>) {
        if !input.clicked {
            return;
        }
        match act {
            Act::Campaign => self.navigate(Intent::Open(Screen::Campaigns)),
            Act::Skirmish => self.navigate(Intent::Open(Screen::Skirmish)),
            Act::Multiplayer => self.navigate(Intent::Open(Screen::Multiplayer)),
            Act::Load => self.open_saves(),
            Act::Settings => self.open_settings(),
            Act::Feedback => self.open_feedback(),
            Act::MusicPrevious => self.step_menu_music(-1),
            Act::MusicNext => self.step_menu_music(1),
            // The editor edits the repository: installed games have no editor.
            Act::Editor if self.paths.repository().is_some() => self.requests.editor = true,
            Act::Editor => {}
            Act::Exit => self.apply(Intent::Quit),
        }
    }

    /// The menu's effects, the release plaque and the music switcher.
    pub(super) fn show_main_menu(&mut self) {
        let t = held_clock().unwrap_or_else(|| (Instant::now() - self.started).as_secs_f32());
        animate(&mut self.host, t, self.view);
        self.releases.show_plaque(&mut self.host.ui, &self.updater);
        if let Some(data) = self.data.clone() {
            self.show_menu_music(&data);
        }
    }
}

/// `CANOPY_MENU_TIME=<seconds>` holds the menu's animation clock there, so captures of
/// it can be compared pixel for pixel.
fn held_clock() -> Option<f32> {
    static HELD: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *HELD.get_or_init(|| std::env::var("CANOPY_MENU_TIME").ok()?.parse().ok())
}

/// The art's size, in which effect positions are given.
const ART: [f32; 2] = [3840.0, 2160.0];
/// Light shafts: art x at the top (the god rays through the canopy) and their sway phase.
const RAYS: [(f32, f32); 5] = [
    (1536.0, 0.0),
    (1848.0, 1.3),
    (2160.0, 2.1),
    (2424.0, 3.4),
    (2640.0, 4.2),
];
/// Art pixels per pixel of the old 1672-wide art, for drifts given in its units.
const UNIT: f32 = ART[0] / 1672.0;
const MOTES: usize = 24;

/// Deterministic hash noise in 0–1.
fn noise(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9e37_79b9) ^ salt.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    (x & 0xffff) as f32 / 65535.0
}

/// Maps art coordinates to logical screen coordinates under `object-fit: cover`.
fn cover(view: [f32; 2]) -> impl Fn([f32; 2]) -> [f32; 2] {
    let scale = (view[0] / ART[0]).max(view[1] / ART[1]);
    let offset = [
        (view[0] - ART[0] * scale) / 2.0,
        (view[1] - ART[1] * scale) / 2.0,
    ];
    move |[x, y]| [offset[0] + x * scale, offset[1] + y * scale]
}

/// Animates the effects for time `t` (seconds) in a view of `view` logical pixels.
fn animate(host: &mut UiHost, t: f32, view: [f32; 2]) {
    let map = cover(view);
    let scale = (view[0] / ART[0]).max(view[1] / ART[1]);
    let ui = &mut host.ui;
    if let Some(list) = ui.find("main-menu/effects/rays") {
        for (i, (x, phase)) in RAYS.iter().enumerate() {
            if let Some(node) = ui.child(list, i) {
                let sway = (t * 0.17 + phase).sin() * 24.0 * UNIT;
                let [sx, sy] = map([*x + sway, -120.0 * UNIT]);
                ui.set_shift(node, sx - 60.0, sy);
                ui.set_opacity(node, 0.35 + 0.3 * (t * 0.23 + phase * 1.7).sin().abs());
            }
        }
    }
    if let Some(list) = ui.find("main-menu/effects/motes") {
        for i in 0..MOTES {
            let Some(node) = ui.child(list, i) else {
                continue;
            };
            let base = [
                noise(i as u32, 4) * ART[0] * 0.75 + ART[0] * 0.2,
                noise(i as u32, 5) * ART[1] * 0.8,
            ];
            let speed = 6.0 + noise(i as u32, 6) * 10.0;
            let x = base[0] + ((t * 0.11 + i as f32).sin() * 30.0 + t * speed * 0.4) * UNIT;
            let y = base[1] + ((t * 0.07 + i as f32 * 2.0).cos() * 18.0 - t * speed * 0.2) * UNIT;
            let wrapped = [x.rem_euclid(ART[0]), y.rem_euclid(ART[1])];
            let [sx, sy] = map(wrapped);
            ui.set_shift(node, sx, sy);
            let twinkle = 0.5 + 0.5 * (t * (0.6 + noise(i as u32, 7)) + i as f32).sin();
            ui.set_opacity(node, 0.12 + 0.35 * twinkle * scale.min(1.5));
        }
    }
}
