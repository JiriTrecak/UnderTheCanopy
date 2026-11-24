//! Saved games (`layouts/saves.json`, over the main menu or the game menu): the list,
//! loading, deleting (asked first), exporting and importing, and saving the running
//! match from the game menu or as the autosave. The save format and library are
//! `crate::saves`'s.

use super::{
    Game, Input,
    dialog::{Ask, Dialog},
    flow::{Intent, Origin, Overlay},
    in_match::MatchKind,
    loading::{Job, PendingStart, Rerun},
    match_ui::MenuPage,
    widgets,
};
use crate::saves::{self, MatchIdentity, NewSave, SaveLibrary, SaveMeta};
use crate::world::MatchRequest;
use anyhow::Result;
use canopy_ui::text::escape;
use std::path::Path;

/// The saved games and what the overlay lists of them.
pub struct Saves {
    library: SaveLibrary,
    /// The saves listed, which the overlay's buttons index.
    pub list: Vec<SaveMeta>,
    pub status: String,
}

impl Saves {
    pub fn new(user: &Path) -> Self {
        Self {
            library: SaveLibrary::new(user),
            list: Vec::new(),
            status: String::new(),
        }
    }
}

/// The saves overlay's actions (`saves.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Load,
    Delete,
    Export,
    Import,
    Back,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "saves.load" => Self::Load,
            "saves.delete" => Self::Delete,
            "saves.export" => Self::Export,
            "saves.import" => Self::Import,
            "saves.back" => Self::Back,
            _ => return None,
        })
    }
}

impl Game {
    pub(super) fn saves_act(&mut self, act: Act, input: &Input<'_>) {
        if !input.clicked {
            return;
        }
        let meta = input.index.and_then(|i| self.saves.list.get(i)).cloned();
        match act {
            Act::Load => {
                if let Some(meta) = meta {
                    self.load_save(&meta.id);
                }
            }
            Act::Delete => {
                if let Some(meta) = meta {
                    self.ask(Dialog {
                        ask: Ask::DeleteSave(meta.id.clone()),
                        title: tr!("menu.delete-save-q"),
                        body: tr!("menu.removed-for-good", name = &escape(&meta.name)),
                        confirm: tr!("menu.delete"),
                    });
                }
            }
            Act::Export => {
                if let Some(meta) = meta {
                    self.export_save(&meta);
                }
            }
            Act::Import => self.import_save(),
            Act::Back => self.apply(Intent::Back),
        }
    }

    /// Deletes save `id` (asked first) and lists the saves again.
    pub(super) fn delete_save(&mut self, id: &str) {
        if let Err(error) = self.saves.library.delete(id) {
            self.saves.status = tr!("menu.cannot-delete", error = &format!("{error:#}"));
        }
        self.list_saves();
    }

    /// The window is closing on a local match: it is kept as the autosave.
    pub(super) fn autosave(&mut self) {
        let Some(playing) = &self.playing else {
            return;
        };
        let Some(mode) = playing.kind.save_mode() else {
            return;
        };
        if playing.outcome.is_some() || self.match_menu.result.is_some() {
            return;
        }
        if let Some(body) = playing.save() {
            let result = self.saves.library.write(
                &NewSave {
                    name: &tr!("menu.autosave"),
                    mode,
                    map_name: &playing.map_name,
                    identity: &playing.identity,
                    player: playing.me,
                    body: &body,
                },
                Some(saves::AUTOSAVE),
            );
            match result {
                Ok(_) => tracing::info!("autosaved"),
                Err(error) => tracing::warn!(%error, "autosave failed"),
            }
        }
    }

    /// Loads save `id` (from the list); a campaign save continues its step.
    pub(super) fn load_save(&mut self, id: &str) {
        let Some(data) = self.data.clone() else {
            return;
        };
        let attempt = (|| -> Result<(SaveMeta, saves::SaveBody)> {
            let meta = self.saves.library.meta(id)?;
            let map = data.map(&meta.identity.map_id).ok_or_else(|| {
                anyhow::anyhow!("the map {} is not in this game", meta.identity.map_id)
            })?;
            let bytes = map.identity()?;
            let here = data.match_identity(map, &bytes);
            self.saves.library.read(id, Some(&here))
        })();
        let (meta, body) = match attempt {
            Ok(x) => x,
            Err(error) => {
                self.saves.status = tr!("menu.cannot-load", error = &format!("{error:#}"));
                return;
            }
        };
        let kind = match meta.mode {
            saves::Mode::Skirmish => MatchKind::Skirmish,
            saves::Mode::Campaign => MatchKind::Campaign,
        };
        let origin = if self.flow.in_match() {
            self.flow.origin().clone()
        } else {
            Origin::MainMenu
        };
        let setup = body.world.setup.clone();
        // A campaign save continues its step: Retry starts it as the campaign would.
        let (origin, campaign) = match self.campaign_of_save(&data, &meta.identity.map_id) {
            Some((play, start)) => {
                let origin = Origin::Campaign {
                    campaign: play.campaign.clone(),
                };
                self.campaign.play = Some(play);
                (origin, Some(start))
            }
            None => (origin, None),
        };
        self.match_menu.last = Some(Rerun {
            map: meta.identity.map_id.clone(),
            setup: setup.clone(),
            me: meta.player,
            kind,
            origin: origin.clone(),
            colors: None,
            campaign,
            autoplay: false,
        });
        let start = PendingStart {
            camera: body.camera,
            groups: body.groups.clone(),
            ..PendingStart::new(kind, meta.player, &meta.identity.map_id)
        };
        let job = Job::Match(Box::new(MatchRequest {
            map: meta.identity.map_id.clone(),
            setup,
            me: meta.player,
            resume: Some(body.world),
            session: None,
            colors: None,
            replay: None,
            map_path: None,
            campaign: None,
            autoplay: false,
        }));
        self.saves.status.clear();
        self.start_loading(job, start, origin);
    }

    /// Exports a save to a file the player picks.
    pub(super) fn export_save(&mut self, meta: &SaveMeta) {
        let Some(path) = crate::files::save_as(&SaveLibrary::export_name(meta)) else {
            return;
        };
        self.saves.status = match self.saves.library.export(&meta.id, &path) {
            Ok(meta) => tr!("menu.exported", name = &escape(&meta.name)),
            Err(error) => tr!("menu.cannot-export", error = &format!("{error:#}")),
        };
    }

    /// Imports an exported save the player picks: checked like a
    /// load (the map and content here, the match's mode in a match), then listed.
    pub(super) fn import_save(&mut self) {
        let Some(data) = self.data.clone() else {
            return;
        };
        let Some(path) = crate::files::open() else {
            return;
        };
        let mode = if self.flow.in_match() {
            self.playing.as_ref().and_then(|p| p.kind.save_mode())
        } else {
            None
        };
        let here = |identity: &MatchIdentity| -> Result<MatchIdentity> {
            let map = data.map(&identity.map_id).ok_or_else(|| {
                anyhow::anyhow!("the map {} is not in this game", identity.map_id)
            })?;
            let bytes = map.identity()?;
            Ok(data.match_identity(map, &bytes))
        };
        match self.saves.library.import(&path, mode, here) {
            Ok(meta) => {
                self.list_saves();
                self.saves.status = tr!("menu.imported", name = &escape(&meta.name));
            }
            Err(error) => {
                self.saves.status = tr!("menu.cannot-import", error = &format!("{error:#}"))
            }
        }
    }

    /// The saves overlay, over the main menu or the game menu.
    pub(super) fn open_saves(&mut self) {
        self.list_saves();
        self.saves.status.clear();
        self.apply(Intent::Show(Overlay::Saves));
    }

    pub(super) fn list_saves(&mut self) {
        self.saves.list = self.saves.library.list();
        // In a match only saves of its mode are listed (campaign and skirmish saves are
        // kept apart); the main menu lists every save.
        if self.flow.in_match()
            && let Some(mode) = self.playing.as_ref().and_then(|p| p.kind.save_mode())
        {
            self.saves.list.retain(|s| s.mode == mode);
        }
    }

    /// The game menu's save page: the match saved under the name typed.
    pub(super) fn save_game(&mut self) {
        let name = self
            .host
            .ui
            .find("game-menu/save-page/name")
            .and_then(|n| self.host.ui.text(n).map(str::to_owned))
            .unwrap_or_default();
        self.save_game_named(&name);
        self.match_menu.page = MenuPage::Main;
    }

    /// Saves the running match as `name`; the game menu says how it went.
    pub(super) fn save_game_named(&mut self, name: &str) {
        let Some(playing) = &self.playing else {
            return;
        };
        let Some(mode) = playing.kind.save_mode() else {
            self.match_menu.status = tr!("menu.multiplayer-no-save");
            return;
        };
        let Some(body) = playing.save() else {
            self.match_menu.status = tr!("menu.match-no-answer");
            return;
        };
        let result = self.saves.library.write(
            &NewSave {
                name,
                mode,
                map_name: &playing.map_name,
                identity: &playing.identity,
                player: playing.me,
                body: &body,
            },
            None,
        );
        self.match_menu.status = match result {
            Ok(meta) => tr!("menu.saved", name = &escape(&meta.name)),
            Err(error) => tr!("menu.cannot-save", error = &format!("{error:#}")),
        };
    }

    pub(super) fn show_saves(&mut self) {
        let ui = &mut self.host.ui;
        if let Some(list) = ui.find("saves/list") {
            ui.set_count(list, self.saves.list.len());
        }
        for (i, meta) in self.saves.list.iter().enumerate() {
            let base = format!("saves/list/{i}");
            widgets::text(ui, &format!("{base}/name"), &escape(&meta.name));
            let mode = match meta.mode {
                saves::Mode::Skirmish => tr!("match.kind-skirmish"),
                saves::Mode::Campaign => tr!("match.kind-campaign"),
            };
            widgets::text(
                ui,
                &format!("{base}/meta"),
                &format!(
                    "{} · {mode} · {} · {}",
                    escape(&meta.map_name),
                    saves::format_time(meta.saved_at),
                    crate::format::clock(meta.tick)
                ),
            );
        }
        widgets::visible(ui, "saves/empty", self.saves.list.is_empty());
        widgets::text(ui, "saves/status", &self.saves.status);
        widgets::visible(ui, "saves/status", !self.saves.status.is_empty());
    }
}
