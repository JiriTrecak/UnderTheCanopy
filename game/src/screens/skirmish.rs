//! Skirmish setup (`layouts/skirmish.json`): a battlefield from the map library,
//! every start filled by a human (at most one) or a computer player of a difficulty, each
//! with a race, a starting hero, a team and a colour.
//!
//! Teams (D20): every slot has one; "No team" lets the simulation give the slot a team
//! of its own (free for all). Starting the match is `loading.rs`'s; the player row is
//! shared with the lobby (`widgets::seat_row`).

use super::{
    Game, Input,
    flow::{Intent, Origin, Screen},
    in_match::MatchKind,
    loading::{Rerun, seed},
    ui_host::UiHost,
    widgets::{self, Palette, SeatField},
};
use crate::data::{GameData, MapEntry};
use canopy_render::Gpu;
use canopy_sim::{Difficulty, MatchSetup, Slot, SlotKind};

/// Team choices offered (`None` is "No team").
pub const TEAMS: u8 = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct SlotChoice {
    /// The start's player number (1–32).
    pub player: u8,
    pub human: bool,
    /// A computer's level (Warcraft III's "Computer (Easy)" in the controller choice).
    pub difficulty: Difficulty,
    pub race: String,
    pub hero: Option<String>,
    pub team: Option<u8>,
    /// Palette colour (`config/players.json`); the player number's own when `None`.
    pub color: Option<u8>,
    /// Left out of the match (Warcraft III's closed slot): a map's start nobody takes.
    pub closed: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Skirmish {
    /// Map id.
    pub map: Option<String>,
    pub slots: Vec<SlotChoice>,
    /// The map's options as chosen (D204); defaults for the rest.
    pub options: std::collections::BTreeMap<String, String>,
}

impl Skirmish {
    pub fn maps(data: &GameData) -> Vec<&MapEntry> {
        data.skirmish_maps().collect()
    }

    pub fn map_index(&self, data: &GameData) -> Option<usize> {
        let id = self.map.as_deref()?;
        Self::maps(data).iter().position(|m| m.id() == id)
    }

    /// Chooses a map; keeps the human's seat where the new map has it.
    pub fn choose_map(&mut self, data: &GameData, index: usize) {
        let maps = Self::maps(data);
        let Some(map) = maps.get(index) else {
            return;
        };
        let human = self.slots.iter().find(|s| s.human).map(|s| s.player);
        let old = std::mem::take(&mut self.slots);
        let default_race = widgets::races(data)
            .first()
            .map(|r| r.0.clone())
            .unwrap_or_else(|| data.content.rules.default_race.clone());
        self.slots = map
            .starts
            .iter()
            .enumerate()
            .map(|(i, &player)| {
                let kept = old.iter().find(|s| s.player == player);
                let race = kept.map_or(default_race.clone(), |s| s.race.clone());
                let hero = kept
                    .and_then(|s| s.hero.clone())
                    .or_else(|| widgets::heroes(data, &race).1);
                SlotChoice {
                    player,
                    human: match human {
                        Some(h) => h == player,
                        None => i == 0,
                    },
                    difficulty: kept.map_or(Difficulty::Normal, |s| s.difficulty),
                    race,
                    hero,
                    team: map
                        .locked_teams
                        .iter()
                        .find(|t| t.0 == player)
                        .map(|t| t.1)
                        .or_else(|| kept.and_then(|s| s.team)),
                    color: kept.and_then(|s| s.color),
                    closed: kept.is_some_and(|s| s.closed),
                }
            })
            .collect();
        if !self.slots.iter().any(|s| s.human)
            && let Some(first) = self.slots.first_mut()
        {
            first.human = human.is_none();
        }
        if self.map.as_deref() != Some(map.id()) {
            self.options.clear();
        }
        self.map = Some(map.id().to_string());
    }

    /// Chooses choice `choice` of the map's option `row`.
    pub fn choose_option(&mut self, data: &GameData, row: usize, choice: usize) {
        let maps = Self::maps(data);
        let Some(map) = self.map_index(data).and_then(|i| maps.get(i)) else {
            return;
        };
        if let Some(option) = map.options.get(row)
            && let Some((id, _)) = option.choices.get(choice)
        {
            self.options.insert(option.id.clone(), id.clone());
        }
    }

    /// Makes slot `i` the human (every other slot becomes a computer) or a computer.
    pub fn set_human(&mut self, i: usize, human: bool) {
        if i >= self.slots.len() {
            return;
        }
        for (j, slot) in self.slots.iter_mut().enumerate() {
            if j == i {
                slot.human = human;
            } else if human {
                slot.human = false;
            }
        }
    }

    pub fn set_race(&mut self, data: &GameData, i: usize, race: &str) {
        if let Some(slot) = self.slots.get_mut(i)
            && slot.race != race
        {
            slot.race = race.to_string();
            slot.hero = widgets::heroes(data, race).1;
        }
    }

    pub fn human(&self) -> Option<u8> {
        self.slots
            .iter()
            .find(|s| s.human)
            .map(|s| s.player.saturating_sub(1))
    }

    /// The colour slot `i` shows: its choice or its player number's own.
    pub fn color(&self, i: usize) -> u8 {
        self.slots
            .get(i)
            .map_or(0, |s| s.color.unwrap_or(s.player.saturating_sub(1)))
    }

    /// Colours slot `row` may take out of `count`: its own and those no other slot has.
    pub fn free_colors(&self, row: usize, count: usize) -> Vec<u8> {
        let taken = (0..self.slots.len())
            .filter(|&i| i != row)
            .map(|i| self.color(i));
        widgets::free_colors(taken, count)
    }

    /// Gives slot `i` the `option`-th of its free colours out of `count`.
    pub fn set_color(&mut self, i: usize, option: usize, count: usize) {
        if let Some(&c) = self.free_colors(i, count).get(option)
            && let Some(s) = self.slots.get_mut(i)
        {
            s.color = Some(c);
        }
    }

    /// Palette colours by player number (as the lobby's), when any slot chose its own.
    pub fn colors(&self) -> Option<Vec<usize>> {
        self.slots.iter().any(|s| s.color.is_some()).then(|| {
            widgets::colors_by_player(
                self.slots
                    .iter()
                    .enumerate()
                    .map(|(i, slot)| (slot.player.saturating_sub(1), self.color(i))),
            )
        })
    }

    /// The frozen match: slots in start order, the human named.
    pub fn setup(&self, seed: u32, name: &str) -> MatchSetup {
        MatchSetup {
            seed: seed.max(1),
            slots: self
                .slots
                .iter()
                .filter(|s| !s.closed)
                .map(|s| Slot {
                    difficulty: if s.human {
                        Difficulty::Normal
                    } else {
                        s.difficulty
                    },
                    player: s.player.saturating_sub(1),
                    kind: if s.human {
                        SlotKind::Human
                    } else {
                        SlotKind::Ai
                    },
                    name: s.human.then(|| name.to_string()),
                    team: s.team,
                    hero: s.hero.clone(),
                    race: Some(s.race.clone()),
                })
                .collect(),
            options: self.options.clone(),
            ..Default::default()
        }
    }

    pub fn show(
        &self,
        host: &mut UiHost,
        gpu: &Gpu,
        data: &GameData,
        palette: &Palette,
        name: &str,
    ) {
        let maps = Self::maps(data);
        let index = self.map_index(data);
        widgets::map_list(host, gpu, data, "skirmish/maps", &maps, index);
        let map = index.and_then(|i| maps.get(i).copied());
        let me = self.human();
        widgets::map_preview(host, gpu, data, palette, "skirmish", map, me);
        let races = widgets::races(data);
        let mut teams = vec![tr!("replays.no-team")];
        teams.extend((1..=TEAMS).map(|t| tr!("mp.team", number = t)));
        let mut controllers = vec![tr!("hud.role-human")];
        controllers.extend(
            Difficulty::ALL
                .iter()
                .map(|d| crate::text::tr(&format!("skirmish.ai-{}", d.name()))),
        );
        controllers.push(tr!("skirmish.closed"));
        let sandbox = map.is_some_and(|m| m.sandbox);
        if let Some(list) = host.ui.find("skirmish/players") {
            host.ui.set_count(list, self.slots.len());
        }
        for (i, slot) in self.slots.iter().enumerate() {
            let base = format!("skirmish/players/{i}");
            let sub = if slot.closed {
                tr!("skirmish.closed")
            } else if slot.human {
                if name.is_empty() {
                    tr!("skirmish.you")
                } else {
                    name.to_string()
                }
            } else {
                tr!("hud.role-computer")
            };
            // A map may lock a seat's team (D198).
            let locked = map.is_some_and(|m| m.locked_teams.iter().any(|t| t.0 == slot.player));
            let row = widgets::SeatRow {
                base: &base,
                choices: &base,
                number: slot.player,
                color: self.color(i),
                name: &tr!("hud.player", number = slot.player),
                sub: &sub,
                controller: ("controller", &controllers, controller(slot)),
                controller_enabled: !sandbox,
                teams: &teams,
                team: slot.team.map_or(0, |t| usize::from(t) + 1),
                team_shown: true,
                team_enabled: !sandbox && !locked,
                races: &races,
                race: &slot.race,
                hero: slot.hero.as_deref(),
                colors: &self.free_colors(i, palette.len()),
                picks_shown: !sandbox,
                editable: true,
            };
            widgets::seat_row(&mut host.ui, data, palette, &row);
        }
        let ui = &mut host.ui;
        let options = map.map_or(&[][..], |m| m.options.as_slice());
        widgets::map_options(ui, "skirmish/options", options, &self.options, true);
        widgets::text(
            ui,
            "skirmish/status",
            &match me {
                Some(p) => tr!("skirmish.playing-as", number = p + 1),
                None => tr!("skirmish.observer"),
            },
        );
        widgets::text(
            ui,
            "skirmish/rules-caption",
            &if sandbox {
                tr!("skirmish.testbed")
            } else {
                tr!("match.victory")
            },
        );
        widgets::text(
            ui,
            "skirmish/rules",
            &if sandbox {
                tr!("skirmish.sandbox-rules")
            } else {
                tr!("skirmish.rules")
            },
        );
        let label = if map.is_none() {
            tr!("skirmish.no-maps")
        } else if sandbox {
            tr!("skirmish.open-testbed")
        } else if me.is_none() {
            tr!("skirmish.watch")
        } else {
            tr!("skirmish.start")
        };
        widgets::text(ui, "skirmish/start", &label);
        widgets::enabled(ui, "skirmish/start", map.is_some());
    }

    /// Applies a row's dropdown choice; `colors` is the palette's size.
    pub fn choose(
        &mut self,
        data: &GameData,
        field: SeatField,
        slot: usize,
        option: usize,
        colors: usize,
    ) {
        match field {
            SeatField::Controller => {
                // Human, each computer level, then Closed.
                let closed = option == Difficulty::ALL.len() + 1;
                self.set_human(slot, option == 0);
                if let Some(s) = self.slots.get_mut(slot) {
                    s.closed = closed;
                }
                if let (Some(s), Some(&d)) = (
                    self.slots.get_mut(slot),
                    option.checked_sub(1).and_then(|o| Difficulty::ALL.get(o)),
                ) {
                    s.difficulty = d;
                }
            }
            SeatField::Team => {
                let locked = Self::maps(data)
                    .get(self.map_index(data).unwrap_or(usize::MAX))
                    .is_some_and(|m| {
                        self.slots
                            .get(slot)
                            .is_some_and(|s| m.locked_teams.iter().any(|t| t.0 == s.player))
                    });
                if let Some(s) = self.slots.get_mut(slot)
                    && !locked
                {
                    s.team = (option > 0).then(|| (option - 1) as u8);
                }
            }
            SeatField::Race => {
                if let Some((id, _)) = widgets::races(data).get(option) {
                    let id = id.clone();
                    self.set_race(data, slot, &id);
                }
            }
            SeatField::Color => self.set_color(slot, option, colors),
            SeatField::Hero => {
                if let Some(s) = self.slots.get_mut(slot) {
                    let (heroes, _) = widgets::heroes(data, &s.race);
                    if let Some((id, _)) = heroes.get(option) {
                        s.hero = Some(id.clone());
                    }
                }
            }
        }
    }
}

/// The skirmish screen's actions (`skirmish.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Back,
    /// A battlefield of the list (the list hosting a lobby shares it).
    Map,
    Seat(SeatField),
    /// A choice of one of the map's options (D204).
    Option,
    Start,
    Replays,
}

impl Act {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name.strip_prefix("skirmish.")? {
            "back" => Self::Back,
            "map" => Self::Map,
            "controller" => Self::Seat(SeatField::Controller),
            "team" => Self::Seat(SeatField::Team),
            "race" => Self::Seat(SeatField::Race),
            "hero" => Self::Seat(SeatField::Hero),
            "color" => Self::Seat(SeatField::Color),
            "option" => Self::Option,
            "start" => Self::Start,
            "replays" => Self::Replays,
            _ => return None,
        })
    }
}

impl Game {
    pub(super) fn skirmish_act(&mut self, act: Act, input: &Input<'_>, data: &GameData) {
        match act {
            Act::Back if input.clicked => self.navigate(Intent::Back),
            Act::Map if input.clicked => {
                let Some(i) = input.index else {
                    return;
                };
                if input.path().starts_with("multiplayer/") {
                    self.mp.selected_map = i;
                    self.mp.seats = 0;
                } else {
                    self.skirmish.choose_map(data, i);
                }
            }
            Act::Seat(field) => {
                if let (Some(slot), Some(option)) = (input.index, input.selected) {
                    let colors = self.palette.len();
                    self.skirmish.choose(data, field, slot, option, colors);
                }
            }
            Act::Option => {
                if let (Some(row), Some(option)) = (input.index, input.selected) {
                    self.skirmish.choose_option(data, row, option);
                }
            }
            Act::Start if input.clicked => self.start_skirmish(),
            Act::Replays if input.clicked => self.navigate(Intent::Open(Screen::Replays)),
            Act::Back | Act::Map | Act::Start | Act::Replays => {}
        }
    }

    /// Starts the match as set up.
    pub(super) fn start_skirmish(&mut self) {
        let Some(map) = self.skirmish.map.clone() else {
            return;
        };
        let setup = self.skirmish.setup(seed(), &self.settings.display_name());
        self.start_rerun(Rerun {
            map,
            me: self.skirmish.human(),
            setup,
            kind: MatchKind::Skirmish,
            origin: Origin::Skirmish,
            colors: self.skirmish.colors(),
            campaign: None,
            autoplay: false,
        });
    }
}

/// The controller choice of `slot`: Human, then a computer of each difficulty.
fn controller(slot: &SlotChoice) -> usize {
    if slot.closed {
        Difficulty::ALL.len() + 1
    } else if slot.human {
        0
    } else {
        1 + Difficulty::ALL
            .iter()
            .position(|&d| d == slot.difficulty)
            .unwrap_or(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::placement::MAX_PLAYERS;

    fn slot(player: u8, human: bool) -> SlotChoice {
        SlotChoice {
            player,
            human,
            difficulty: Difficulty::Normal,
            race: "r".into(),
            hero: None,
            team: None,
            color: None,
            closed: false,
        }
    }

    #[test]
    fn at_most_one_human_and_teams_reach_the_setup() {
        let mut s = Skirmish {
            map: Some("m".into()),
            slots: vec![slot(1, true), slot(2, false), slot(3, false)],
            ..Default::default()
        };
        s.set_human(2, true);
        assert_eq!(s.human(), Some(2));
        assert_eq!(s.slots.iter().filter(|x| x.human).count(), 1);
        s.set_human(2, false);
        assert_eq!(s.human(), None, "everyone a computer: watch the match");
        s.slots[0].team = Some(0);
        s.slots[1].team = Some(0);
        s.set_human(0, true);
        let setup = s.setup(7, "Ann");
        assert_eq!(setup.seed, 7);
        let players: Vec<u8> = setup.slots.iter().map(|x| x.player).collect();
        assert_eq!(players, [0, 1, 2]);
        // A closed slot is left out (Warcraft III's), and taking it again opens it.
        let mut closed = s.clone();
        closed.slots[1].closed = true;
        let players: Vec<u8> = closed
            .setup(7, "Ann")
            .slots
            .iter()
            .map(|x| x.player)
            .collect();
        assert_eq!(players, [0, 2]);
        assert_eq!(setup.slots[0].kind, SlotKind::Human);
        assert_eq!(setup.slots[0].name.as_deref(), Some("Ann"));
        assert_eq!(setup.slots[1].kind, SlotKind::Ai);
        assert_eq!(setup.slots[1].team, Some(0));
        assert_eq!(setup.slots[2].team, None);
        let teams = canopy_sim::teams::Teams::new(&setup);
        assert_eq!(
            teams.relation(
                canopy_content::placement::Owner::Player(0),
                canopy_content::placement::Owner::Player(1)
            ),
            canopy_sim::teams::Relation::Ally
        );
    }

    #[test]
    fn each_colour_goes_to_one_slot_and_reaches_the_match_by_player() {
        let mut s = Skirmish {
            map: Some("m".into()),
            slots: vec![slot(1, true), slot(2, false)],
            ..Default::default()
        };
        assert_eq!(s.colors(), None, "own colours: nothing to pass on");
        // Slot 2 may not take slot 1's colour (0).
        assert!(!s.free_colors(1, 8).contains(&0));
        let gold = s.free_colors(1, 8).iter().position(|&c| c == 5).unwrap();
        s.set_color(1, gold, 8);
        assert_eq!(s.color(1), 5);
        assert!(!s.free_colors(0, 8).contains(&5));
        let colors = s.colors().unwrap();
        assert_eq!((colors[0], colors[1]), (0, 5));
        // At 32 seats each still has a colour of its own, and every player reaches the match.
        let mut s = Skirmish {
            map: Some("m".into()),
            slots: (1..=MAX_PLAYERS).map(|p| slot(p, p == 1)).collect(),
            ..Default::default()
        };
        let colours = usize::from(MAX_PLAYERS);
        assert_eq!(
            s.free_colors(31, colours),
            [31],
            "every other colour is taken"
        );
        s.slots.swap(0, 31);
        s.set_color(0, 0, colours);
        assert_eq!(s.setup(1, "Ann").slots[0].player, 31);
        assert_eq!(s.colors().unwrap().len(), 32);
    }
}
