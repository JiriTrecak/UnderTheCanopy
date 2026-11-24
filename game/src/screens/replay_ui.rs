//! The replay viewer's controls and statistics (D60, `layouts/replay.json`), over the
//! observer HUD: a bar with every player's colour, goods, supply and hero; a statistics
//! panel with tabs (resources, army, losses, production); and the transport above the HUD
//! dock: play and pause, the time, the timeline (click or drag to jump; the part the
//! background analysis has reached jumps fastest), speeds and whose vision shows. An out
//! of sync notice shows once playback leaves the recorded match.

use super::{in_match::Playing, ui_host::UiHost, widgets};
use crate::data::GameData;
use crate::format::{long_clock, thousands};
use crate::sim::{ColonyStats, Control, REPLAY_SPEEDS, ReplayLive};
use canopy_render::Gpu;
use canopy_ui::{Action, ActionKind, Color, Tooltip, Ui, text::escape};

/// Ticks the arrow keys skip (10 s).
pub const SKIP_TICKS: u32 = 400;

/// The statistics panel's tabs.
pub const TABS: [&str; 4] = [
    "replay.tab-resources",
    "replay.tab-army",
    "replay.tab-units-lost",
    "replay.tab-production",
];

#[derive(Debug, Clone, PartialEq)]
pub struct ReplayUi {
    pub details: bool,
    pub tab: usize,
    /// Where the timeline is being dragged, 0–1.
    pub drag: Option<f32>,
    /// The transport's pause, as asked.
    pub held: bool,
    pub speed: f32,
}

impl Default for ReplayUi {
    fn default() -> Self {
        Self {
            details: false,
            tab: 0,
            drag: None,
            held: false,
            speed: 1.0,
        }
    }
}

/// The replay viewer's actions (`replay.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Play or pause; at the end, play again.
    Play,
    /// The statistics panel.
    Details,
    Tab,
    Speed,
    /// Everyone's view or one player's fog of war.
    Vision,
    /// The timeline, dragged or clicked.
    Scrub,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "replay.play" => Self::Play,
            "replay.details" => Self::Details,
            "replay.tab" => Self::Tab,
            "replay.speed" => Self::Speed,
            "replay.vision" => Self::Vision,
            "replay.scrub" => Self::Scrub,
            _ => return None,
        })
    }
}

impl ReplayUi {
    /// Fresh controls for a new replay.
    pub fn reset(&mut self) {
        *self = Self {
            details: self.details,
            tab: self.tab,
            ..Self::default()
        };
    }

    fn live(playing: &Playing) -> Option<ReplayLive> {
        playing.status().replay
    }

    /// Play or pause (Space); at the end, plays again from the start.
    pub fn toggle(&mut self, playing: &Playing) {
        let Some(r) = Self::live(playing) else {
            return;
        };
        if r.at_end {
            playing.game.sim().control(Control::Seek(r.start));
            self.held = false;
        } else {
            self.held = !self.held;
        }
        playing.game.sim().control(Control::Hold(self.held));
    }

    /// Skips `ticks` forward (or back when negative), from the time shown.
    pub fn skip(&mut self, playing: &Playing, ticks: i64) {
        let Some(r) = Self::live(playing) else {
            return;
        };
        let from = r.seeking.unwrap_or(r.tick);
        let to = (i64::from(from) + ticks).clamp(i64::from(r.start), i64::from(r.end)) as u32;
        playing.game.sim().control(Control::Seek(to));
    }

    /// The viewer's actions.
    pub fn act(&mut self, act: Act, action: &Action, playing: &mut Playing) {
        let clicked = matches!(
            action.kind,
            ActionKind::Click { .. } | ActionKind::Hotkey { .. } | ActionKind::Toggled(_)
        );
        match act {
            Act::Play if clicked => self.toggle(playing),
            Act::Details if clicked => self.details = !self.details,
            Act::Tab if clicked => {
                if let Some(i) = action.index {
                    self.tab = i.min(TABS.len() - 1);
                }
            }
            Act::Speed if clicked => {
                if let Some(&speed) = action.index.and_then(|i| REPLAY_SPEEDS.get(i)) {
                    self.speed = speed;
                    playing.game.sim().control(Control::Speed(speed));
                }
            }
            Act::Play | Act::Details | Act::Tab | Act::Speed => {}
            Act::Vision => {
                if let ActionKind::Selected(i) = action.kind {
                    let player = (i > 0)
                        .then(|| playing.names.get(i - 1).map(|(slot, _)| *slot))
                        .flatten();
                    playing.game.set_vision(player);
                }
            }
            Act::Scrub => match action.kind {
                ActionKind::DragStart { at, .. } | ActionKind::Drag { at } => {
                    self.drag = Some(at.x.clamp(0.0, 1.0));
                }
                ActionKind::DragEnd { at } => {
                    self.drag = None;
                    if let Some(r) = Self::live(playing) {
                        let span = r.end.saturating_sub(r.start);
                        let to = r.start + (at.x.clamp(0.0, 1.0) * span as f32).round() as u32;
                        playing.game.sim().control(Control::Seek(to));
                    }
                }
                _ => {}
            },
        }
    }

    /// Fills the replay's controls and statistics; `view` is the window's logical size.
    pub fn show(
        &self,
        host: &mut UiHost,
        gpu: &Gpu,
        data: &GameData,
        playing: &Playing,
        view: [f32; 2],
        scale: f32,
    ) {
        let Some(r) = Self::live(playing) else {
            return;
        };
        let colonies = playing
            .newest()
            .and_then(|s| s.colonies.clone())
            .unwrap_or_default();
        self.chips(host, gpu, data, playing, &colonies);
        let ui = &mut host.ui;
        widgets::checked(ui, "replay/top/details", self.details);
        widgets::visible(ui, "replay/panel", self.details);
        if self.details {
            self.panel(ui, data, playing, &colonies, &r);
        }
        self.transport(ui, playing, &r, view, scale);
    }

    fn chips(
        &self,
        host: &mut UiHost,
        gpu: &Gpu,
        data: &GameData,
        playing: &Playing,
        colonies: &[ColonyStats],
    ) {
        if let Some(list) = host.ui.find("replay/top/chips") {
            host.ui.set_count(list, colonies.len());
        }
        for (i, row) in colonies.iter().enumerate() {
            let base = format!("replay/top/chips/{i}");
            // Icons first (they borrow the host to load images).
            let goods: Vec<_> = row
                .colony
                .goods
                .iter()
                .map(|g| {
                    let def = data.content.definition(g.item.as_str());
                    let icon = def
                        .and_then(|d| widgets::asset_image(data, d.icon.as_str()))
                        .and_then(|p| host.pack_image(gpu, &data.pack, &p));
                    (
                        icon,
                        g.stored,
                        def.map_or_else(|| g.item.to_string(), |d| d.name.clone()),
                    )
                })
                .collect();
            let hero = row.heroes.first().map(|h| {
                let d = data.content.definitions.get(usize::from(h.definition.0));
                let icon = d
                    .and_then(|d| widgets::asset_image(data, d.icon.as_str()))
                    .and_then(|p| host.pack_image(gpu, &data.pack, &p));
                (
                    icon,
                    h.level,
                    h.status,
                    d.map_or(String::new(), |d| d.name.clone()),
                )
            });
            let ui = &mut host.ui;
            let [cr, cg, cb] = playing.color_of(row.player);
            if let Some(n) = ui.find(&format!("{base}/stripe")) {
                ui.set_color(n, Some(Color::rgba(cr, cg, cb, 255)));
            }
            let defeated = playing.newest().is_some_and(|s| {
                s.view
                    .defeated
                    .contains(&canopy_content::placement::Owner::Player(row.player))
            });
            if let Some(n) = ui.find(&base) {
                ui.set_opacity(n, if defeated { 0.55 } else { 1.0 });
            }
            widgets::text(
                ui,
                &format!("{base}/name"),
                &escape(&playing.name_of(row.player)),
            );
            if let Some(list) = ui.find(&format!("{base}/goods")) {
                ui.set_count(list, goods.len());
            }
            for (j, (icon, stored, name)) in goods.iter().enumerate() {
                let g = format!("{base}/goods/{j}");
                if let Some(n) = ui.find(&format!("{g}/icon")) {
                    ui.set_image(n, *icon);
                }
                widgets::text(ui, &format!("{g}/amount"), &thousands(*stored));
                let income = row.income.get(j).copied().unwrap_or(0);
                if let Some(n) = ui.find(&g) {
                    ui.set_tooltip(
                        n,
                        Some(Tooltip {
                            title: name.clone(),
                            body: tr!(
                                "replay.goods-tip",
                                stored = &thousands(*stored),
                                income = &thousands(income)
                            ),
                            ..Tooltip::default()
                        }),
                    );
                }
            }
            let s = &row.colony.supply;
            widgets::text(
                ui,
                &format!("{base}/supply"),
                &format!("{}/{}", s.committed, s.capacity),
            );
            widgets::visible(ui, &format!("{base}/hero"), hero.is_some());
            if let Some((icon, level, status, name)) = hero {
                if let Some(n) = ui.find(&format!("{base}/hero/icon")) {
                    ui.set_image(n, icon);
                }
                let level_text = match status {
                    crate::sim::HeroStatus::Alive => tr!("replay.hero-level", level = level),
                    other => tr!(
                        "replay.hero-level-status",
                        level = level,
                        status = &other.label()
                    ),
                };
                widgets::text(ui, &format!("{base}/hero/level"), &level_text);
                if let Some(n) = ui.find(&format!("{base}/hero")) {
                    ui.set_tooltip(
                        n,
                        Some(Tooltip {
                            title: tr!("replay.hero-title", name = &name, level = level),
                            body: tr!("replay.heroes-in-all", count = row.heroes.len()),
                            ..Tooltip::default()
                        }),
                    );
                }
            }
        }
    }

    fn panel(
        &self,
        ui: &mut Ui,
        data: &GameData,
        playing: &Playing,
        colonies: &[ColonyStats],
        r: &ReplayLive,
    ) {
        if let Some(tabs) = ui.find("replay/panel/tabs") {
            ui.set_count(tabs, TABS.len());
            for (i, label) in TABS.iter().enumerate() {
                if let Some(t) = ui.child(tabs, i) {
                    ui.set_text(t, &crate::text::tr(label));
                    ui.set_checked(t, i == self.tab);
                }
            }
        }
        widgets::text(
            ui,
            "replay/panel/clock",
            &tr!(
                "replay.clock",
                at = &long_clock(r.tick - r.start),
                length = &long_clock(r.end - r.start)
            ),
        );
        let goods: Vec<String> = colonies
            .first()
            .map(|c| {
                c.colony
                    .goods
                    .iter()
                    .map(|g| {
                        data.content
                            .definition(g.item.as_str())
                            .map_or_else(|| g.item.to_string(), |d| d.name.clone())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let wide = self.tab == 3;
        let keys = |keys: &[&str]| keys.iter().map(|k| crate::text::tr(k)).collect::<Vec<_>>();
        let (head, footer): (Vec<String>, String) = match self.tab {
            0 => {
                let mut h: Vec<String> = goods.clone();
                h.extend(keys(&[
                    "replay.gathered",
                    "replay.supply",
                    "replay.workers",
                ]));
                (h, tr!("replay.resources-footer"))
            }
            1 => (
                keys(&[
                    "replay.army",
                    "replay.army-value",
                    "replay.workers",
                    "replay.buildings",
                    "replay.heroes",
                    "replay.supply",
                ]),
                tr!("replay.army-footer"),
            ),
            2 => (
                keys(&[
                    "replay.units-lost",
                    "replay.buildings-lost",
                    "replay.value-lost",
                    "replay.units-killed",
                    "replay.buildings-killed",
                    "replay.value-killed",
                ]),
                tr!("replay.losses-footer"),
            ),
            _ => (Vec::new(), tr!("replay.production-footer")),
        };
        if let Some(cols) = ui.find("replay/panel/columns") {
            ui.set_count(cols, head.len());
            for (i, label) in head.iter().enumerate() {
                if let Some(c) = ui.child(cols, i) {
                    ui.set_text(c, &escape(label));
                }
            }
        }
        widgets::visible(ui, "replay/panel/wide-head", wide);
        widgets::visible(ui, "replay/panel/columns", !wide);
        widgets::text(ui, "replay/panel/wide-head", "In production");
        widgets::text(ui, "replay/panel/footer", &footer);
        if let Some(rows) = ui.find("replay/panel/rows") {
            ui.set_count(rows, colonies.len());
        }
        for (i, row) in colonies.iter().enumerate() {
            let base = format!("replay/panel/rows/{i}");
            let [cr, cg, cb] = playing.color_of(row.player);
            if let Some(n) = ui.find(&format!("{base}/swatch")) {
                ui.set_color(n, Some(Color::rgba(cr, cg, cb, 255)));
            }
            widgets::text(
                ui,
                &format!("{base}/name"),
                &escape(&playing.name_of(row.player)),
            );
            let t = &row.tally;
            let cells: Vec<String> = match self.tab {
                0 => {
                    let mut c: Vec<String> = row
                        .colony
                        .goods
                        .iter()
                        .enumerate()
                        .map(|(j, g)| {
                            format!(
                                "{} [color=#a3bf8a]+{}[/color]",
                                thousands(g.stored),
                                thousands(row.income.get(j).copied().unwrap_or(0))
                            )
                        })
                        .collect();
                    c.push(thousands(t.gathered.values().sum()));
                    c.push(format!(
                        "{}/{}",
                        row.colony.supply.committed, row.colony.supply.capacity
                    ));
                    c.push(thousands(row.workers));
                    c
                }
                1 => vec![
                    thousands(row.army),
                    thousands(row.army_value),
                    thousands(row.workers),
                    thousands(row.buildings),
                    if row.heroes.is_empty() {
                        "—".into()
                    } else {
                        row.heroes
                            .iter()
                            .map(|h| tr!("replay.hero-level", level = h.level))
                            .collect::<Vec<_>>()
                            .join(", ")
                    },
                    format!(
                        "{}/{}",
                        row.colony.supply.committed, row.colony.supply.capacity
                    ),
                ],
                2 => vec![
                    thousands(t.units_lost),
                    thousands(t.buildings_lost),
                    thousands(t.value_lost),
                    thousands(t.units_killed),
                    thousands(t.buildings_killed),
                    thousands(t.value_killed),
                ],
                _ => Vec::new(),
            };
            if let Some(list) = ui.find(&format!("{base}/cells")) {
                ui.set_visible(list, !wide);
                ui.set_count(list, cells.len());
                for (j, text) in cells.iter().enumerate() {
                    if let Some(c) = ui.child(list, j) {
                        ui.set_text(c, text);
                    }
                }
            }
            widgets::visible(ui, &format!("{base}/wide"), wide);
            if wide {
                let text = if row.production.is_empty() {
                    format!(
                        "[color=#869591]{}[/color]",
                        tr!("replay.nothing-in-production")
                    )
                } else {
                    row.production
                        .iter()
                        .map(|p| {
                            let count = if p.count > 1 {
                                format!(" ×{}", p.count)
                            } else {
                                String::new()
                            };
                            let progress = p.progress.map_or(String::new(), |v| {
                                format!(" [color=#a3bf8a]{:.0}%[/color]", v * 100.0)
                            });
                            format!("{}{count}{progress}", escape(&p.name))
                        })
                        .collect::<Vec<_>>()
                        .join("  ·  ")
                };
                widgets::text(ui, &format!("{base}/wide"), &text);
            }
        }
    }

    fn transport(
        &self,
        ui: &mut Ui,
        playing: &Playing,
        r: &ReplayLive,
        view: [f32; 2],
        scale: f32,
    ) {
        let span = r.end.saturating_sub(r.start).max(1);
        let shown = r.seeking.unwrap_or(r.tick);
        let at = |tick: u32| (tick.saturating_sub(r.start) as f32 / span as f32).clamp(0.0, 1.0);
        let fraction = self.drag.unwrap_or(at(shown));
        let target = r.start + (fraction * span as f32).round() as u32;
        widgets::text(
            ui,
            "replay/dock/transport/play",
            &if r.at_end {
                tr!("replay.replay")
            } else if self.held {
                tr!("replay.play")
            } else {
                tr!("replay.pause")
            },
        );
        widgets::text(
            ui,
            "replay/dock/transport/time",
            &long_clock(target.saturating_sub(r.start)),
        );
        widgets::text(ui, "replay/dock/transport/end", &long_clock(span));
        if let Some(n) = ui.find("replay/dock/transport/timeline/played") {
            ui.set_value(n, fraction);
        }
        if let Some(n) = ui.find("replay/dock/transport/timeline/analysed") {
            ui.set_value(n, at(r.analysed));
        }
        let width = ui
            .find("replay/dock/transport/timeline")
            .and_then(|n| ui.rect(n))
            .map_or(0.0, |rect| rect.w / scale.max(0.1));
        if let Some(n) = ui.find("replay/dock/transport/timeline/thumb") {
            ui.set_shift(n, fraction * width - 3.0, 0.0);
        }
        widgets::visible(
            ui,
            "replay/dock/transport/timeline/desync-mark",
            r.desync.is_some(),
        );
        if let (Some(d), Some(n)) = (
            r.desync,
            ui.find("replay/dock/transport/timeline/desync-mark"),
        ) {
            ui.set_shift(n, at(d) * width - 1.0, 0.0);
        }
        if let Some(speeds) = ui.find("replay/dock/transport/speeds") {
            ui.set_count(speeds, REPLAY_SPEEDS.len());
            for (i, s) in REPLAY_SPEEDS.iter().enumerate() {
                if let Some(b) = ui.child(speeds, i) {
                    let label = if *s < 1.0 {
                        "½×".to_string()
                    } else {
                        format!("{s}×")
                    };
                    ui.set_text(b, &label);
                    ui.set_checked(b, (s - r.speed).abs() < 0.01);
                }
            }
        }
        let mut vision = vec![tr!("replay.everyone")];
        vision.extend(playing.names.iter().map(|(_, n)| escape(n)));
        let selected = playing
            .game
            .vision()
            .and_then(|p| playing.names.iter().position(|(slot, _)| *slot == p))
            .map_or(0, |i| i + 1);
        widgets::options(ui, "replay/dock/transport/vision", &vision, selected);
        widgets::visible(ui, "replay/dock/desync", r.desync.is_some());
        if let Some(d) = r.desync {
            widgets::text(
                ui,
                "replay/dock/desync",
                &tr!("replay.desync", at = &long_clock(d.saturating_sub(r.start))),
            );
            if let Some(n) = ui.find("replay/dock/desync") {
                ui.set_tooltip(
                    n,
                    Some(Tooltip {
                        title: tr!("replay.out-of-sync"),
                        body: tr!("replay.out-of-sync-tip"),
                        ..Tooltip::default()
                    }),
                );
            }
        }
        // Above the HUD dock.
        let dock_top = ui
            .find("hud/dock")
            .and_then(|d| ui.rect(d))
            .filter(|rect| rect.h > 0.0)
            .map_or(view[1], |rect| rect.y / scale.max(0.1));
        if let Some(n) = ui.find("replay/dock") {
            ui.set_shift(n, 0.0, -(view[1] - dock_top + 10.0).max(10.0));
        }
    }
}
