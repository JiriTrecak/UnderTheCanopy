//! The screens' sounds (D97): the pack's sounds and the game's sound events bound once,
//! interface sounds, the main menu's music and its track switcher, a campaign step's
//! music and a story page's narration. A match plays its own sounds (the play module).

use super::{Game, widgets};
use crate::data::GameData;
use canopy_content::campaign::Step;
use canopy_ui::text::escape;

impl Game {
    /// The pack's sounds and the game's sound events, once: the base's, then every
    /// campaign's own (D97). A match binds its own content over them.
    pub(super) fn bind_sounds(&mut self, data: &GameData) {
        if self.audio.library().is_empty() {
            match data.take_sounds() {
                Some(library) => *self.audio.library_mut() = library,
                None => {
                    if let Err(error) = self.audio.load(&data.pack) {
                        tracing::warn!(%error, "sounds not loaded");
                    }
                }
            }
        }
        if !self.sounds_bound {
            self.sounds_bound = true;
            self.audio.bind_sounds(&data.content.sounds);
            for c in &data.campaigns {
                self.audio.bind_sounds(&c.sounds());
            }
        }
    }

    /// The main menu's music (`rules/sounds.json` → `menu`), unless it already plays.
    pub(super) fn play_menu_music(&mut self, data: &GameData) {
        self.bind_sounds(data);
        let menu = &data.content.rules.sounds.menu;
        let playing = self.audio.current_music();
        let ours = menu
            .iter()
            .filter_map(|id| self.audio.event(id.as_str()))
            .any(|e| playing.is_some_and(|p| self.audio.bank().clips(e).contains(&p)));
        if ours {
            return;
        }
        if let Some(playlist) = self.audio.playlist(menu.iter().map(|id| id.as_str())) {
            self.audio.play_music(playlist);
        }
    }

    /// Which of the menu's tracks plays now (an index into `rules/sounds.json` → `menu`).
    fn menu_track(&self, data: &GameData) -> Option<usize> {
        let playing = self.audio.current_music()?;
        data.content.rules.sounds.menu.iter().position(|id| {
            self.audio
                .event(id.as_str())
                .is_some_and(|e| self.audio.bank().clips(e).contains(&playing))
        })
    }

    /// The menu's track switcher: the track playing by name, shown while there are several.
    pub(super) fn show_menu_music(&mut self, data: &GameData) {
        let menu = &data.content.rules.sounds.menu;
        widgets::visible(&mut self.host.ui, "main-menu/music", menu.len() > 1);
        let name = self
            .menu_track(data)
            .and_then(|i| data.content.sounds.get(menu[i].as_str()))
            .and_then(|event| event.clips.first())
            .and_then(|clip| data.content.asset_definition(clip.as_str()))
            .map_or_else(String::new, |r| escape(&r.name));
        widgets::text(&mut self.host.ui, "main-menu/music/name", &name);
    }

    /// Plays the menu's track `step` places from the one playing, alone and looping.
    pub(super) fn step_menu_music(&mut self, step: isize) {
        let Some(data) = self.data.clone() else {
            return;
        };
        let menu = &data.content.rules.sounds.menu;
        if menu.is_empty() {
            return;
        }
        let at = self.menu_track(&data).unwrap_or(0) as isize;
        let next = (at + step).rem_euclid(menu.len() as isize) as usize;
        if let Some(mut playlist) = self.audio.playlist([menu[next].as_str()]) {
            playlist.shuffle = false;
            playlist.crossfade = 1.5;
            self.audio.play_music(playlist);
        }
    }

    /// A step's music, when it names one (a music sound event).
    pub(super) fn play_step_music(&mut self, data: &GameData, step: &Step) {
        let Some(music) = step.music() else {
            return;
        };
        self.bind_sounds(data);
        if let Some(playlist) = self.audio.playlist([music.as_str()]) {
            self.audio.play_music(playlist);
        }
    }

    /// Story narration for the page on screen, once per page (a dialogue sound event).
    /// Whether it is heard (there is a sound device and the voice started).
    pub(super) fn play_narration(&mut self, data: &GameData, event: &str) -> bool {
        self.bind_sounds(data);
        self.audio
            .event(event)
            .and_then(|event| self.audio.play_event(event, canopy_audio::At::Listener))
            .is_some()
            && self.audio.has_output()
    }

    /// An interface sound by what it marks (`rules/sounds.json` → `interface`).
    pub(super) fn interface_sound(&mut self, name: &str) {
        let Some(data) = self.data.clone() else {
            return;
        };
        self.bind_sounds(&data);
        if let Some(event) = data
            .content
            .rules
            .sounds
            .interface
            .get(name)
            .and_then(|id| self.audio.event(id.as_str()))
        {
            self.audio.play_event(event, canopy_audio::At::Listener);
        }
    }
}
