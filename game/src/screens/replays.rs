//! The replays screen (D60, `layouts/replays.json`): the recorded matches in the replays
//! folder, newest first, with the selected one's details; Watch, Rename, Delete and Show
//! in Finder. Replays this game cannot play (other content, a newer format, a missing or
//! changed map) are listed but cannot be watched, with the reason. Watching one starts
//! the viewer (`replay_ui.rs`); recording and playing replays is `crate::replay`'s.

use super::{
    Game, Input,
    dialog::{Ask, Dialog},
    flow::{Intent, Origin},
    in_match::{MatchKind, Watching},
    loading::{Job, PendingStart},
    ui_host::UiHost,
    widgets::{self, Palette},
};
use crate::data::GameData;
use crate::replay::{
    format::Header,
    library::{Entry, Library},
};
use crate::saves;
use crate::world::MatchRequest;
use anyhow::Result;
use canopy_render::Gpu;
use canopy_ui::{ActionKind, text::escape};
use std::path::Path;
use std::sync::Arc;

/// The replays folder and the screen's list.
pub struct Replays {
    pub library: Library,
    pub entries: Vec<Entry>,
    pub selected: usize,
    pub status: String,
    /// Renaming the selected replay: the field shows.
    pub renaming: bool,
    pub rename_text: String,
}

/// Why `header` cannot be watched with `data`, if it cannot.
pub fn unplayable(header: &Header, data: &GameData) -> Option<String> {
    if header.identity.content_digest != data.content_digest {
        return Some(if header.game_version == env!("CARGO_PKG_VERSION") {
            tr!(
                "replays.other-content",
                version = header.game_version.as_str()
            )
        } else {
            tr!(
                "replays.recorded-in",
                version = header.game_version.as_str()
            )
        });
    }
    if header.map_included {
        return None;
    }
    match data.map(&header.identity.map_id) {
        None => Some(tr!("replays.map-missing", map = header.map_name.as_str())),
        Some(map) => {
            let digest = map.identity().map(|d| crate::saves::digest(&d)).ok();
            (digest.as_deref() != Some(header.identity.map_digest.as_str()))
                .then(|| tr!("replays.map-changed", map = header.map_name.as_str()))
        }
    }
}

/// Names and races of the players in a line.
fn players_line(header: &Header) -> String {
    header
        .players
        .iter()
        .map(|p| p.name.clone())
        .collect::<Vec<_>>()
        .join(" · ")
}

impl Replays {
    /// The replays in folder `dir`.
    pub fn new(dir: &Path) -> Self {
        Self {
            library: Library::new(dir),
            entries: Vec::new(),
            selected: 0,
            status: String::new(),
            renaming: false,
            rename_text: String::new(),
        }
    }

    /// Reads the folder again, keeping the selection by name where it can.
    pub fn refresh(&mut self) {
        let selected = self.entries.get(self.selected).map(|e| e.name.clone());
        self.entries = self.library.list();
        self.selected = selected
            .and_then(|n| self.entries.iter().position(|e| e.name == n))
            .unwrap_or(0);
        self.renaming = false;
    }

    pub fn selected(&self) -> Option<&Entry> {
        self.entries.get(self.selected)
    }

    /// Whether the selected replay can be watched; the reason when it cannot.
    pub fn watchable(&self, data: &GameData) -> Result<(), String> {
        let entry = self.selected().ok_or("No replay selected")?;
        let header = entry.header.as_ref().map_err(Clone::clone)?;
        match unplayable(header, data) {
            Some(reason) => Err(reason),
            None => Ok(()),
        }
    }

    pub fn show(&self, host: &mut UiHost, gpu: &Gpu, data: &GameData, palette: &Palette) {
        if let Some(list) = host.ui.find("replays/list") {
            host.ui.set_count(list, self.entries.len());
        }
        widgets::text(
            &mut host.ui,
            "replays/count",
            &match self.entries.len() {
                0 => String::new(),
                n => tr!("replays.count", count = n),
            },
        );
        widgets::visible(&mut host.ui, "replays/empty", self.entries.is_empty());
        for (i, entry) in self.entries.iter().enumerate() {
            let base = format!("replays/list/{i}");
            let (meta, players, thumb, playable) = match &entry.header {
                Ok(h) => (
                    format!(
                        "{} · {} · {} · {}",
                        h.map_name,
                        crate::saves::format_time(h.recorded_at),
                        crate::format::long_clock(h.duration()),
                        h.result.label()
                    ),
                    players_line(h),
                    data.map(&h.identity.map_id).and_then(|m| m.preview.clone()),
                    unplayable(h, data).is_none(),
                ),
                Err(_) => (tr!("replays.unreadable"), String::new(), None, false),
            };
            let image = thumb.and_then(|p| host.pack_image(gpu, &data.pack, &p));
            if let Some(node) = host.ui.find(&format!("{base}/thumb")) {
                host.ui.set_image(node, image);
            }
            let ui = &mut host.ui;
            widgets::text(ui, &format!("{base}/name"), &escape(&entry.name));
            widgets::text(ui, &format!("{base}/meta"), &escape(&meta));
            widgets::text(ui, &format!("{base}/players"), &escape(&players));
            widgets::checked(ui, &base, i == self.selected);
            if let Some(node) = ui.find(&base) {
                ui.set_opacity(node, if playable { 1.0 } else { 0.55 });
            }
        }
        self.show_details(host, gpu, data, palette);
    }

    fn show_details(&self, host: &mut UiHost, gpu: &Gpu, data: &GameData, palette: &Palette) {
        let entry = self.selected();
        let header = entry.and_then(|e| e.header.as_ref().ok());
        let preview = header
            .and_then(|h| data.map(&h.identity.map_id))
            .and_then(|m| m.preview.clone())
            .and_then(|p| host.pack_image(gpu, &data.pack, &p));
        if let Some(node) = host.ui.find("replays/preview/image") {
            host.ui.set_image(node, preview);
        }
        let ui = &mut host.ui;
        widgets::visible(ui, "replays/preview/empty", preview.is_none());
        widgets::text(
            ui,
            "replays/title",
            &entry.map_or_else(String::new, |e| escape(&e.name)),
        );
        let meta = match (entry, header) {
            (Some(e), Some(h)) => tr!(
                "replays.meta",
                mode = &h.mode.name(),
                map = &escape(&h.map_name),
                result = &h.result.label(),
                time = &crate::saves::format_time(h.recorded_at),
                length = &crate::format::long_clock(h.duration()),
                version = h.game_version.as_str(),
                kb = e.bytes.div_ceil(1024)
            ),
            (Some(e), None) => tr!(
                "replays.cannot-read-error",
                error = &escape(e.header.as_ref().err().map_or("", String::as_str))
            ),
            _ => String::new(),
        };
        widgets::text(ui, "replays/meta", &meta);
        widgets::visible(ui, "replays/rename", self.renaming);
        let players = header.map_or(&[][..], |h| &h.players[..]);
        if let Some(list) = ui.find("replays/players") {
            ui.set_count(list, players.len());
        }
        for (i, p) in players.iter().enumerate() {
            let base = format!("replays/players/{i}");
            if let Some(n) = ui.find(&format!("{base}/swatch")) {
                ui.set_color(n, Some(palette.solid(p.color as u8)));
            }
            let me = header.and_then(|h| h.recorder) == Some(p.slot);
            widgets::text(
                ui,
                &format!("{base}/name"),
                &if me {
                    tr!("replays.recorded-by", name = &escape(&p.name))
                } else {
                    escape(&p.name)
                },
            );
            let race = p
                .race
                .as_deref()
                .and_then(|r| data.content.rules.races.get(r))
                .map(|r| r.name.clone());
            let hero = p
                .hero
                .as_deref()
                .and_then(|h| data.content.definition(h))
                .map(|d| d.name.clone());
            let mut sub = vec![if p.computer {
                tr!("hud.role-computer")
            } else {
                tr!("hud.role-human")
            }];
            sub.extend(race);
            sub.extend(hero);
            sub.push(match p.team {
                Some(t) => tr!("mp.team", number = t + 1),
                None => tr!("replays.no-team"),
            });
            sub.push(palette.name(p.color as u8));
            widgets::text(ui, &format!("{base}/sub"), &escape(&sub.join(" · ")));
            let result = header
                .and_then(|h| h.ending.as_ref())
                .map_or_else(String::new, |e| {
                    if e.winner == Some(p.slot) {
                        tr!("match.result-won")
                    } else if e.defeated.contains(&p.slot) {
                        tr!("match.result-defeated")
                    } else {
                        String::new()
                    }
                });
            widgets::text(ui, &format!("{base}/result"), &result);
        }
        let reason = match (entry, header) {
            (_, Some(h)) => unplayable(h, data),
            (Some(_), None) => Some(tr!("replays.cannot-read")),
            (None, None) => None,
        };
        let status = if self.status.is_empty() {
            reason.clone().unwrap_or_default()
        } else {
            self.status.clone()
        };
        widgets::text(ui, "replays/status", &escape(&status));
        widgets::visible(ui, "replays/status", !status.is_empty());
        widgets::enabled(ui, "replays/watch", header.is_some() && reason.is_none());
        widgets::enabled(ui, "replays/rename-open", entry.is_some() && !self.renaming);
        widgets::enabled(ui, "replays/delete", entry.is_some());
    }
}

/// The replays screen's actions (`replays.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Back,
    /// A replay of the list (a double click watches it).
    Select,
    Watch,
    Rename,
    /// The new name's field.
    RenameName,
    RenameConfirm,
    RenameCancel,
    Delete,
    /// The replays folder in the file manager.
    Reveal,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "replays.back" => Self::Back,
            "replays.select" => Self::Select,
            "replays.watch" => Self::Watch,
            "replays.rename" => Self::Rename,
            "replays.rename-name" => Self::RenameName,
            "replays.rename-confirm" => Self::RenameConfirm,
            "replays.rename-cancel" => Self::RenameCancel,
            "replays.delete" => Self::Delete,
            "replays.reveal" => Self::Reveal,
            _ => return None,
        })
    }
}

impl Game {
    pub(super) fn replays_act(&mut self, act: Act, input: &Input<'_>) {
        if act == Act::RenameName {
            match &input.action.kind {
                ActionKind::TextChanged(text) => self.replays.rename_text = text.clone(),
                ActionKind::Submitted(text) => {
                    self.replays.rename_text = text.clone();
                    self.rename_replay();
                }
                _ => {}
            }
            return;
        }
        if !input.clicked {
            return;
        }
        match act {
            Act::Back => self.navigate(Intent::Back),
            Act::Select => {
                if let Some(i) = input.index {
                    self.replays.selected = i;
                    self.replays.renaming = false;
                    self.replays.status.clear();
                    if input.double() {
                        self.watch_selected();
                    }
                }
            }
            Act::Watch => self.watch_selected(),
            Act::Rename => {
                if let Some(entry) = self.replays.selected() {
                    let name = entry.name.clone();
                    self.replays.renaming = true;
                    self.replays.rename_text = name.clone();
                    widgets::text(&mut self.host.ui, "replays/rename/field", &name);
                    let field = self.host.ui.find("replays/rename/field");
                    self.host.ui.focus(field);
                }
            }
            Act::RenameName => {}
            Act::RenameConfirm => self.rename_replay(),
            Act::RenameCancel => self.replays.renaming = false,
            Act::Delete => {
                if let Some(entry) = self.replays.selected() {
                    self.ask(Dialog {
                        ask: Ask::DeleteReplay(entry.name.clone()),
                        title: tr!("menu.delete-replay-q"),
                        body: tr!("menu.removed-for-good", name = &escape(&entry.name)),
                        confirm: tr!("menu.delete"),
                    });
                }
            }
            Act::Reveal => {
                let dir = self.replays.library.dir().to_path_buf();
                if let Err(error) = std::fs::create_dir_all(&dir)
                    .map_err(anyhow::Error::from)
                    .and_then(|()| crate::files::reveal(&dir))
                {
                    self.replays.status =
                        tr!("menu.cannot-open-folder", error = &format!("{error:#}"));
                }
            }
        }
    }

    /// Deletes replay `name` (asked first) and lists the folder again.
    pub(super) fn delete_replay(&mut self, name: &str) {
        self.replays.status = match self.replays.library.delete(name) {
            Ok(()) => tr!("menu.deleted", name = &escape(name)),
            Err(error) => tr!("menu.cannot-delete", error = &format!("{error:#}")),
        };
        self.replays.refresh();
    }

    pub(super) fn rename_replay(&mut self) {
        let Some(entry) = self.replays.selected() else {
            return;
        };
        let from = entry.name.clone();
        let to = self.replays.rename_text.clone();
        match self.replays.library.rename(&from, &to) {
            Ok(name) => {
                self.replays.status = tr!("menu.renamed", name = &escape(&name));
                self.replays.refresh();
                if let Some(i) = self.replays.entries.iter().position(|e| e.name == name) {
                    self.replays.selected = i;
                }
            }
            Err(error) => {
                self.replays.status = tr!("menu.cannot-rename", error = &format!("{error:#}"))
            }
        }
    }

    pub(super) fn watch_selected(&mut self) {
        let Some(data) = self.data.clone() else {
            return;
        };
        if let Err(reason) = self.replays.watchable(&data) {
            self.replays.status = reason;
            return;
        }
        if let Some(entry) = self.replays.selected() {
            let path = entry.path.clone();
            let name = entry.name.clone();
            self.watch_replay(&path, Some(name));
        }
    }

    /// Opens the replay at `path` in the viewer; leaving it returns to the replays.
    pub(super) fn watch_replay(&mut self, path: &std::path::Path, name: Option<String>) {
        let Some(data) = self.data.clone() else {
            return;
        };
        let attempt =
            (|| -> Result<(crate::replay::format::Replay, Option<std::path::PathBuf>)> {
                let replay = crate::replay::format::Replay::read(path)?;
                if let Some(reason) = unplayable(&replay.header, &data) {
                    anyhow::bail!("{reason}");
                }
                let map_path = match &replay.body.map {
                    Some(package)
                        if data.map(&replay.header.identity.map_id).is_none_or(|m| {
                            m.identity().map(|d| saves::digest(&d)).ok().as_deref()
                                != Some(replay.header.identity.map_digest.as_str())
                        }) =>
                    {
                        Some(crate::replay::unpack_map(
                            &replay.header,
                            package,
                            &self.paths.cache,
                        )?)
                    }
                    _ => None,
                };
                Ok((replay, map_path))
            })();
        let (replay, map_path) = match attempt {
            Ok(x) => x,
            Err(error) => {
                tracing::warn!(error = %format!("{error:#}"), "cannot watch the replay");
                self.replays.status = tr!("menu.cannot-watch", error = &format!("{error:#}"));
                return;
            }
        };
        let name = name.unwrap_or_else(|| {
            path.file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
        });
        let header = replay.header.clone();
        let colors = replay.body.colors.clone();
        let start = PendingStart {
            colors: colors.clone(),
            watching: Some(Watching {
                name,
                path: path.to_path_buf(),
                header: header.clone(),
            }),
            ..PendingStart::new(MatchKind::Replay, None, &header.identity.map_id)
        };
        let job = Job::Match(Box::new(MatchRequest {
            map: header.identity.map_id.clone(),
            setup: replay.body.setup.clone(),
            me: None,
            resume: None,
            session: None,
            colors,
            replay: Some(Arc::new(replay)),
            map_path,
            campaign: None,
            autoplay: false,
        }));
        self.match_menu.last = None;
        self.start_loading(job, start, Origin::Replays);
    }
}
