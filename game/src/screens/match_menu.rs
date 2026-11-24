//! What the screens do around a running match: its events (the game menu asked for, the
//! outcome, a problem), the game menu's pages, the result and the match overlay's
//! buttons, saving, restarting and leaving, and keeping the match's replay and
//! persistent store when it ends. Drawing these is `match_ui.rs`'s; the match itself is
//! the play module's (`in_match.rs` is the seam).

use super::{
    Ctx, Game, Input,
    flow::{Intent, Overlay},
    in_match::{MatchEvent, MatchKind, Playing},
    loading::Rerun,
    match_ui::{self, MenuPage, MissionHud, ResultModel},
    multiplayer::SavedSeat,
    play_options, widgets,
};
use crate::play::run::Host;
use canopy_ui::{Action, Ui, text::escape};

/// The game menu, the result and what is kept around the running match.
#[derive(Default)]
pub struct MatchMenu {
    pub result: Option<ResultModel>,
    /// The result is hidden to watch the match on (Watch).
    pub result_hidden: bool,
    pub page: MenuPage,
    /// What the game menu says (saved, cannot save).
    pub status: String,
    /// A connection problem over the match: title and body.
    pub problem: Option<(String, String)>,
    pub mission_hud: MissionHud,
    /// The match Restart and Retry play again; none for networked matches and replays.
    pub last: Option<Rerun>,
    /// The local player surrendered the running match.
    pub surrendered: bool,
    /// The result screen's replay was saved under this name.
    pub replay_saved: Option<Result<String, String>>,
}

/// The actions over a running match: the game menu's (`gm.*`), the match overlay's
/// (`overlay.*`), the result's (`result.*`), the mission HUD's (`mission.*`) and
/// autoplay's (`autoplay.*`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Resume,
    /// Pauses a networked match for everyone and closes the menu.
    Pause,
    /// The overlay's Resume of a paused networked match.
    ResumeMatch,
    /// Drop the players the match waits for.
    DropWaited,
    SavePage,
    SaveConfirm,
    /// The save page's name field (Enter saves).
    SaveName,
    PageBack,
    Load,
    Settings,
    Feedback,
    Restart,
    Surrender,
    Exit,
    SaveAndExit,
    SaveAndRestart,
    RestartNow,
    SurrenderNow,
    Leave,
    /// The result hides to watch the match on.
    Watch,
    Retry,
    SaveReplay,
    /// The mission's objectives history.
    History,
    /// The player takes over from autoplay.
    TakeOver,
    /// Autoplay's speed.
    Speed(f32),
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "gm.resume" => Self::Resume,
            "gm.pause" => Self::Pause,
            "overlay.resume" => Self::ResumeMatch,
            "overlay.drop" => Self::DropWaited,
            "gm.save" => Self::SavePage,
            "gm.save-confirm" => Self::SaveConfirm,
            "gm.save-name" => Self::SaveName,
            "gm.page-back" => Self::PageBack,
            "gm.load" => Self::Load,
            "gm.settings" => Self::Settings,
            "gm.feedback" => Self::Feedback,
            "gm.restart" => Self::Restart,
            "gm.surrender" => Self::Surrender,
            "gm.exit" => Self::Exit,
            "gm.save-exit" => Self::SaveAndExit,
            "gm.save-restart" => Self::SaveAndRestart,
            "gm.restart-now" => Self::RestartNow,
            "gm.surrender-now" => Self::SurrenderNow,
            "gm.leave" | "result.leave" | "overlay.leave" => Self::Leave,
            "result.watch" => Self::Watch,
            "result.retry" => Self::Retry,
            "result.save-replay" => Self::SaveReplay,
            "mission.history" => Self::History,
            "autoplay.take" => Self::TakeOver,
            "autoplay.speed1" => Self::Speed(1.0),
            "autoplay.speed2" => Self::Speed(2.0),
            "autoplay.speed4" => Self::Speed(4.0),
            "autoplay.speed8" => Self::Speed(8.0),
            _ => return None,
        })
    }
}

impl Game {
    pub(super) fn match_act(&mut self, act: Act, input: &Input<'_>) {
        // The save page's name field saves on Enter; everything else is a click.
        if act == Act::SaveName {
            if matches!(input.action.kind, canopy_ui::ActionKind::Submitted(_)) {
                self.save_game();
            }
            return;
        }
        if !input.clicked {
            return;
        }
        match act {
            Act::Resume => self.apply(Intent::Back),
            Act::Pause => {
                if let Some(playing) = &self.playing {
                    playing.pause_match();
                }
                self.apply(Intent::Back);
            }
            Act::ResumeMatch => {
                if let Some(playing) = &self.playing
                    && playing.may_resume()
                {
                    playing.resume_match();
                }
            }
            Act::DropWaited => {
                if let Some(playing) = &self.playing {
                    playing.drop_waited();
                }
            }
            Act::SavePage => self.open_save_page(),
            Act::SaveConfirm => self.save_game(),
            Act::SaveName => {}
            Act::PageBack => self.match_menu.page = MenuPage::Main,
            Act::Load => self.open_saves(),
            Act::Settings => self.open_settings(),
            Act::Feedback => self.open_feedback(),
            // Test in game: Back to editor, at once (no surrender, no result).
            Act::Surrender if self.testing.is_some() => {
                self.to_editor = true;
                self.apply(Intent::LeaveMatch);
            }
            Act::Restart | Act::Surrender | Act::Exit => {
                self.match_menu.status.clear();
                self.match_menu.page = match act {
                    Act::Restart => MenuPage::Restart,
                    Act::Surrender => MenuPage::Surrender,
                    _ => MenuPage::Exit,
                };
            }
            Act::SaveAndExit => {
                self.save_game_named(&tr!("menu.save-before-leaving"));
                self.apply(Intent::LeaveMatch);
            }
            Act::SaveAndRestart | Act::RestartNow | Act::Retry => {
                if act == Act::SaveAndRestart {
                    self.save_game_named(&tr!("menu.save-before-restarting"));
                }
                if let Some(rerun) = self.match_menu.last.clone() {
                    self.start_rerun(rerun);
                }
            }
            Act::SurrenderNow => {
                self.match_menu.surrendered = true;
                self.decided(None, true);
            }
            Act::Leave => self.apply(Intent::LeaveMatch),
            Act::Watch => self.match_menu.result_hidden = true,
            Act::SaveReplay => self.save_result_replay(),
            Act::History => {
                let hud = &mut self.match_menu.mission_hud;
                hud.history_open = !hud.history_open;
            }
            Act::TakeOver => {
                if let Some(playing) = &self.playing {
                    playing.autoplay(crate::sim::AutoplayControl::TakeOver);
                }
            }
            Act::Speed(speed) => {
                if let Some(playing) = &self.playing {
                    playing.autoplay(crate::sim::AutoplayControl::Speed(speed));
                }
            }
        }
    }

    /// The game menu's save page, its name field filled with the map and the time.
    fn open_save_page(&mut self) {
        self.match_menu.page = MenuPage::Save;
        let default = self.playing.as_ref().map_or_else(String::new, |p| {
            format!(
                "{} {}",
                p.map_name,
                crate::saves::format_time(crate::saves::now_ms())
            )
        });
        widgets::text(&mut self.host.ui, "game-menu/save-page/name", &default);
        let field = self.host.ui.find("game-menu/save-page/name");
        self.host.ui.focus(field);
    }

    /// What shows over the match: the overlay, the mission HUD, the game menu, the result
    /// and a replay's controls.
    pub(super) fn show_match(&mut self, ctx: &mut Ctx<'_>) {
        let (Some(playing), Some(data)) = (&self.playing, self.data.clone()) else {
            return;
        };
        let gpu = ctx.gpu;
        let top = self.flow.top();
        match_ui::show_overlay(&mut self.host, playing, self.match_menu.problem.as_ref());
        let newest = playing.newest();
        let mission = newest.and_then(|s| s.view.mission.clone());
        let tick = newest.map_or(0, |s| s.view.tick);
        let decided = newest.is_some_and(|s| s.view.outcome.is_some());
        let hud_top = self
            .host
            .ui
            .find("hud/dock")
            .and_then(|d| self.host.ui.rect(d))
            .map(|r| r.y / ctx.scale.max(0.1));
        let hud = &mut self.match_menu.mission_hud;
        hud.hud_top = hud_top;
        hud.shown = playing.game.shown_tick();
        hud.live_speaker = playing.game.live_speaker;
        hud.autoplay = playing.status().autoplay;
        let dt = 1.0 / 60.0;
        hud.show(
            &mut self.host,
            gpu,
            &data,
            mission.as_ref(),
            tick,
            decided,
            dt,
            self.view[1],
        );
        if top == Some(Overlay::GameMenu) {
            match_ui::show_game_menu(
                &mut self.host,
                playing,
                self.match_menu.page,
                &self.match_menu.status,
                self.testing.is_some(),
            );
        }
        if let (Some(result), Some(Overlay::Result)) = (&self.match_menu.result, top) {
            result.show(&mut self.host, &self.palette, playing.kind);
            show_result_replay(&mut self.host.ui, playing, &self.match_menu.replay_saved);
        }
        if playing.watching.is_some() {
            self.replay_ui
                .show(&mut self.host, gpu, &data, playing, self.view, ctx.scale);
        }
    }

    /// The match is over for the screens: kept as the last replay, its store kept, and
    /// everything around it cleared.
    pub(super) fn end_match(&mut self) {
        self.keep_last_match();
        if let Some(save) = self.playing.as_ref().and_then(|p| p.save()) {
            self.keep_persistent(&save.world);
        }
        self.playing = None;
        self.match_menu.surrendered = false;
        self.match_menu.replay_saved = None;
        self.host.ui.show("hud", false);
        crate::play::interface::MapInterface::clear(&mut self.host.ui);
        self.loading = None;
        self.match_menu.result = None;
        self.match_menu.result_hidden = false;
        self.match_menu.problem = None;
        self.match_menu.mission_hud = MissionHud::default();
        self.match_menu.page = MenuPage::Main;
        self.match_menu.status.clear();
        self.clear_actors = true;
        self.campaign.advance_at = None;
    }

    /// Runs the match a frame with the HUD's actions and answers its events.
    pub(super) fn update_match(&mut self, ctx: &mut Ctx<'_>, hud: Vec<Action>) {
        let Some(playing) = &mut self.playing else {
            return;
        };
        if self.settings_dirty {
            // Shortcuts or HUD settings may have changed.
            let options = play_options(&self.settings, &self.catalog);
            if options != self.play_options {
                playing.set_options(&options);
                self.play_options = options;
            }
        }
        let free = self.flow.in_match() && self.flow.overlays().is_empty();
        let mut host = Host {
            window: ctx.window,
            gpu: ctx.gpu,
            renderer: ctx.renderer,
            ui: &mut self.host.ui,
            audio: &mut self.audio,
            size: ctx.size,
            scale: ctx.scale,
        };
        playing.update(&mut host, free);
        playing.act(&mut self.host.ui, hud);
        let events = playing.take_events();
        for event in events {
            match event {
                MatchEvent::MenuRequested => {
                    if self.flow.overlays().is_empty() {
                        if let Some(playing) = &mut self.playing {
                            playing.release_input();
                        }
                        self.match_menu.page = MenuPage::Main;
                        self.match_menu.status.clear();
                        self.apply(Intent::Show(Overlay::GameMenu));
                    }
                }
                MatchEvent::Decided(outcome) => self.decided(Some(outcome), false),
                MatchEvent::Ended(wire) => {
                    if self.match_menu.result.is_none() {
                        let outcome = canopy_sim::state::Outcome {
                            winner: wire.winner.map(canopy_content::placement::Owner::Player),
                            defeated: wire
                                .defeated
                                .iter()
                                .map(|p| canopy_content::placement::Owner::Player(*p))
                                .collect(),
                        };
                        self.decided(Some(outcome), false);
                    }
                }
                MatchEvent::Problem { title, body } => {
                    self.match_menu.problem = Some((title, body))
                }
            }
        }
    }

    /// Shows the result (an outcome, or a surrender); a won campaign mission played
    /// straight through moves the campaign on instead.
    pub(super) fn decided(
        &mut self,
        outcome: Option<canopy_sim::state::Outcome>,
        surrendered: bool,
    ) {
        // A networked match that is over cannot be rejoined (D107).
        if self.playing.as_ref().is_some_and(|p| p.networked) {
            SavedSeat::clear(&self.paths);
        }
        let (Some(playing), Some(data)) = (&self.playing, self.data.clone()) else {
            return;
        };
        let save = playing.save();
        if let Some(body) = &save {
            self.keep_persistent(&body.world);
        }
        let Some(playing) = &self.playing else {
            return;
        };
        let model = ResultModel::build(
            playing,
            &data,
            outcome.as_ref(),
            save.as_ref().map(|b| &b.world),
            surrendered,
        );
        let campaign = playing.kind == MatchKind::Campaign;
        if model.won && campaign && self.won_mission(&data, save.as_ref()) {
            self.match_menu.result = None;
            return;
        }
        let Some(playing) = &self.playing else {
            return;
        };
        if surrendered && !playing.networked {
            playing.pause(true);
        }
        self.match_menu.result = Some(model);
        self.match_menu.result_hidden = false;
        self.dialog = None;
        self.apply(Intent::Decided);
    }

    /// Keeps what the map's script left in the persistent store of the person playing
    /// here (D203): their own seat's, in any match they play (never a replay).
    pub(super) fn keep_persistent(&self, save: &canopy_sim::Save) {
        let Some(playing) = &self.playing else {
            return;
        };
        if playing.watching.is_some() || playing.kind == MatchKind::Replay {
            return;
        }
        let Some(entries) = playing
            .me
            .and_then(|me| canopy_sim::mission::persistent(&save.state, me))
        else {
            return;
        };
        if let Err(error) = crate::persistent::save(&self.paths, &playing.map_id, entries) {
            tracing::warn!(error = %format!("{error:#}"), "the persistent store could not be kept");
        }
    }

    /// Keeps the running match as the last match's replay (overwritten every match), so
    /// it is never lost: when it ends, is left, restarted or the game closes (D60).
    pub(super) fn keep_last_match(&mut self) {
        let Some(playing) = &self.playing else {
            return;
        };
        if playing.watching.is_some() || playing.recorder.is_none() {
            return;
        }
        let result = if playing.outcome.is_some() || self.match_menu.surrendered {
            playing.verdict(self.match_menu.surrendered)
        } else {
            crate::replay::format::Verdict::Left
        };
        if let Some(replay) = playing.replay(result) {
            match self
                .replays
                .library
                .write(&replay, crate::replay::library::LAST_MATCH)
            {
                Ok(_) => tracing::info!(
                    commands = replay.body.commands.len(),
                    ticks = replay.header.duration(),
                    "kept the last match's replay"
                ),
                Err(error) => {
                    tracing::warn!(error = %format!("{error:#}"), "the last match's replay could not be kept")
                }
            }
        }
    }

    /// The result screen's Save replay: the match as `<Map> <date> <time> <result>`.
    pub(super) fn save_result_replay(&mut self) {
        let Some(playing) = &self.playing else {
            return;
        };
        let result = playing.verdict(self.match_menu.surrendered);
        let saved = match playing.replay(result) {
            Some(replay) => {
                let name = crate::replay::default_name(&replay.header);
                self.replays
                    .library
                    .write(&replay, &name)
                    .map_err(|e| format!("{e:#}"))
            }
            None => Err("this match was not recorded".into()),
        };
        self.match_menu.replay_saved = Some(saved);
    }
}

/// The result's Save replay and what became of it.
fn show_result_replay(
    ui: &mut Ui,
    playing: &Playing,
    replay_saved: &Option<Result<String, String>>,
) {
    let recorded = playing.recorder.is_some() && playing.info.is_some();
    widgets::visible(ui, "result/save-replay", recorded);
    let saved = matches!(replay_saved, Some(Ok(_)));
    widgets::enabled(ui, "result/save-replay", !saved);
    widgets::text(
        ui,
        "result/save-replay",
        &if saved {
            tr!("menu.replay-saved")
        } else {
            tr!("menu.save-replay")
        },
    );
    let status = match &replay_saved {
        Some(Ok(name)) => tr!("menu.replay-saved-as", name = &escape(name)),
        Some(Err(error)) => {
            format!(
                "[color=#fca5a5]{}[/color]",
                tr!("menu.replay-not-saved", error = &escape(error))
            )
        }
        None => String::new(),
    };
    widgets::text(ui, "result/replay-status", &status);
    widgets::visible(ui, "result/replay-status", !status.is_empty());
}
