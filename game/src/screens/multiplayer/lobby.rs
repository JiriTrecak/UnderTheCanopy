//! The room before its match (`layouts/lobby.json`): its seats with their races, heroes,
//! teams and colours, its spectators and their places and delay, the map's options, and
//! what the host and each seat may change. The server list, joining and the room's
//! session are `multiplayer.rs`'s.

use super::*;

impl Multiplayer {
    /// The room before its match.
    pub fn show_lobby(&self, host: &mut UiHost, gpu: &Gpu, data: &GameData, palette: &Palette) {
        let Some(session) = &self.session else {
            return;
        };
        let room = self.room();
        let me = session.player();
        let host_seat = self.is_host();
        let map = room.and_then(|r| data.map(&r.map_id));
        widgets::map_preview(host, gpu, data, palette, "lobby", map, me);
        // Markers follow the seats: their colours, and none where nobody will play.
        if let (Some(r), Some(m), Some(list)) = (room, map, host.ui.find("lobby/preview/markers")) {
            for (i, &player) in m.starts.iter().enumerate() {
                let Some(node) = host.ui.child(list, i) else {
                    continue;
                };
                let seat = r.slots.iter().find(|s| s.player + 1 == player);
                let plays =
                    seat.is_some_and(|s| matches!(seat_kind(s), SeatKind::Human | SeatKind::Ai));
                if let Some(s) = seat.filter(|_| plays) {
                    let color = seat_color(s);
                    let shade = if me == Some(s.player) {
                        palette.solid(color)
                    } else {
                        palette.badge(color)
                    };
                    host.ui.set_color(node, Some(shade));
                }
                host.ui.set_visible(
                    node,
                    plays || seat.is_some_and(|s| seat_kind(s) == SeatKind::Open),
                );
            }
        }
        let ui = &mut host.ui;
        widgets::text(
            ui,
            "lobby/map",
            map.map_or_else(
                || room.map_or("", |r| r.map_id.as_str()),
                |m| m.name.as_str(),
            ),
        );
        if let Some(r) = room {
            let count = |kind: SeatKind| r.slots.iter().filter(|s| seat_kind(s) == kind).count();
            let (humans, computers, open) = (
                count(SeatKind::Human),
                count(SeatKind::Ai),
                count(SeatKind::Open),
            );
            widgets::text(ui, "lobby/name", &r.name);
            widgets::text(
                ui,
                "lobby/host",
                &tr!("mp.hosted-by", host = r.host.as_str()),
            );
            let mut parts = vec![tr!("mp.players-count", count = humans)];
            if computers > 0 {
                parts.push(tr!("mp.computers-count", count = computers));
            }
            parts.push(tr!("mp.open-count", count = open));
            widgets::text(
                ui,
                "lobby/room-meta",
                &tr!(
                    "mp.room-meta",
                    parts = &parts.join(" · "),
                    delay = r.input_delay_ms.unwrap_or(0)
                ),
            );
        }
        widgets::text(
            ui,
            "lobby/badge",
            &if host_seat {
                tr!("mp.you-host")
            } else {
                tr!("mp.you-joined")
            },
        );
        widgets::text(
            ui,
            "lobby/copy",
            &if host_seat {
                tr!("mp.host-copy")
            } else {
                tr!("mp.guest-copy")
            },
        );
        let races = widgets::races(data);
        let seats = room.map_or(&[][..], |r| &r.slots[..]);
        if let Some(list) = ui.find("lobby/seats") {
            ui.set_count(list, seats.len());
        }
        let waiting = room.is_some_and(|r| r.state == RoomState::Waiting);
        let teams: Vec<String> = (1..=TEAMS).map(|t| tr!("mp.team", number = t)).collect();
        let open_or_computer = seat_options();
        for (i, seat) in seats.iter().enumerate() {
            let base = format!("lobby/seats/{i}");
            let kind = seat_kind(seat);
            let mine = me == Some(seat.player);
            let plays = matches!(kind, SeatKind::Human | SeatKind::Ai);
            // Your own seat, or a computer's when you host.
            let editable = waiting && (mine || (host_seat && kind == SeatKind::Ai));
            let (name, sub) = match kind {
                SeatKind::Human => {
                    let n = seat.name.clone().unwrap_or_default();
                    (
                        if mine { tr!("match.you", name = &n) } else { n },
                        seat.round_trip_ms.map_or_else(
                            || tr!("mp.connected"),
                            |ms| tr!("mp.connected-rtt", ms = ms),
                        ),
                    )
                }
                SeatKind::Ai => (
                    crate::text::tr(&format!("skirmish.ai-{}", seat.difficulty.name())),
                    tr!("mp.played-by-computer"),
                ),
                SeatKind::Open => (tr!("mp.seat-open"), tr!("mp.waiting-for-player")),
                SeatKind::Closed => (tr!("mp.seat-closed"), tr!("mp.nobody-plays")),
            };
            // The seat: a joined player's name, locked (the host may remove them);
            // otherwise open, closed or computer.
            let joined = match kind {
                SeatKind::Human if host_seat && !mine => {
                    vec![name.clone(), tr!("mp.remove-from-lobby")]
                }
                SeatKind::Human => vec![name.clone()],
                _ => Vec::new(),
            };
            let controller = if kind == SeatKind::Human {
                ("seat", &joined[..], 0)
            } else {
                ("seat", &open_or_computer[..], seat_option(seat))
            };
            let team = seat.team.unwrap_or(seat.player + 1).clamp(1, TEAMS);
            let race = seat_race(data, seat);
            let row = widgets::SeatRow {
                base: &base,
                choices: &format!("{base}/choices"),
                number: seat.player + 1,
                color: seat_color(seat),
                name: &name,
                sub: &sub,
                controller,
                controller_enabled: host_seat && waiting && !mine,
                teams: &teams,
                team: usize::from(team - 1),
                team_shown: plays,
                team_enabled: editable,
                races: &races,
                race: &race,
                hero: seat.hero.as_deref(),
                colors: &free_colors(seats, i, palette.len()),
                picks_shown: plays,
                editable,
            };
            widgets::seat_row(ui, data, palette, &row);
        }
        // Spectators: who watches, the places and delay (the host's), moving between a seat
        // and a spectator place.
        let observers = room.map_or(&[][..], |r| &r.observers[..]);
        if let Some(list) = ui.find("lobby/observers") {
            ui.set_count(list, observers.len());
        }
        for (i, o) in observers.iter().enumerate() {
            let base = format!("lobby/observers/{i}");
            widgets::text(ui, &format!("{base}/name"), &o.name);
            widgets::visible(ui, &format!("{base}/kick"), host_seat && waiting);
        }
        let places = room.map_or(0, |r| r.spectator_places);
        widgets::text(
            ui,
            "lobby/observers-empty",
            &if observers.is_empty() {
                tr!("mp.no-spectators", places = places)
            } else {
                tr!("mp.spectators-of", count = observers.len(), places = places)
            },
        );
        let place_options: Vec<String> = (0..=SPECTATOR_PLACES)
            .map(|n| tr!("mp.spectator-places", count = n))
            .collect();
        widgets::options(ui, "lobby/places", &place_options, places as usize);
        let delays: Vec<String> = OBSERVER_DELAYS
            .iter()
            .map(|&s| {
                if s == 0 {
                    tr!("mp.observer-delay-off")
                } else {
                    tr!("mp.observer-delay", minutes = s / 60)
                }
            })
            .collect();
        let delay = room.map_or(0, |r| r.observer_delay);
        let delay = OBSERVER_DELAYS
            .iter()
            .position(|&s| s == delay)
            .unwrap_or(0);
        widgets::options(ui, "lobby/delay", &delays, delay);
        for id in ["lobby/places", "lobby/delay"] {
            widgets::enabled(ui, id, host_seat && waiting);
        }
        let empty = std::collections::BTreeMap::new();
        let options = map.map_or(&[][..], |m| m.options.as_slice());
        let chosen = room.map_or(&empty, |r| &r.options);
        widgets::map_options(ui, "lobby/options", options, chosen, host_seat && waiting);
        let spectating = me.is_none();
        let open_seat = seats.iter().any(|s| seat_kind(s) == SeatKind::Open);
        let free_place = (observers.len() as u32) < places;
        widgets::text(
            ui,
            "lobby/move",
            &if spectating {
                tr!("mp.take-seat")
            } else {
                tr!("mp.spectate")
            },
        );
        widgets::enabled(
            ui,
            "lobby/move",
            waiting && if spectating { open_seat } else { free_place },
        );
        widgets::text(ui, "lobby/status", &self.status);
        widgets::visible(ui, "lobby/status", !self.status.is_empty());
        widgets::visible(ui, "lobby/start", host_seat);
        widgets::visible(ui, "lobby/waiting", !host_seat);
        widgets::enabled(ui, "lobby/start", host_seat && waiting);
        widgets::text(
            ui,
            "lobby/footnote",
            &if waiting {
                tr!("mp.lobby-open")
            } else {
                tr!("mp.match-starting")
            },
        );
    }

    /// A lobby choice on seat row `row`: the host's seat dropdown, or a race, hero, team or
    /// colour for your own seat (or, hosting, a computer's); `colors` is the palette's size.
    pub fn choose(
        &mut self,
        data: &GameData,
        field: SeatField,
        row: usize,
        option: usize,
        colors: usize,
    ) {
        let Some(session) = &self.session else {
            return;
        };
        let Some(room) = session.room() else {
            return;
        };
        let Some(seat) = room.slots.get(row) else {
            return;
        };
        // `None` addresses this connection's own seat.
        let target = (session.player() != Some(seat.player)).then_some(seat.player);
        let races = widgets::races(data);
        match field {
            SeatField::Controller if seat_kind(seat) != SeatKind::Human => {
                if let Some(&(kind, level)) = SEAT_OPTIONS.get(option) {
                    session.set_seat(seat.player, kind, level);
                }
            }
            // The host's dropdown on another player's seat: their name, or remove them.
            SeatField::Controller => {
                if option == 1 && self.hosting && session.player() != Some(seat.player) {
                    session.kick_player(seat.player);
                }
            }
            SeatField::Team => {
                session.select_team(target, option.min(usize::from(TEAMS) - 1) as u8 + 1)
            }
            SeatField::Race => {
                if let Some((race, _)) = races.get(option) {
                    session.select_race(target, race);
                }
            }
            SeatField::Hero => {
                let (heroes, _) = widgets::heroes(data, &seat_race(data, seat));
                if let Some((hero, _)) = heroes.get(option) {
                    session.select_hero(target, hero);
                }
            }
            SeatField::Color => {
                if let Some(&color) = free_colors(&room.slots, row, colors).get(option) {
                    session.select_color(target, color);
                }
            }
        }
    }

    /// The host's spectator places.
    pub fn set_places(&self, places: usize) {
        if let Some(session) = &self.session {
            session.set_spectator_places(places as u32);
        }
    }

    /// The host's observer delay, by its option.
    pub fn set_delay(&self, option: usize) {
        if let (Some(session), Some(&seconds)) = (&self.session, OBSERVER_DELAYS.get(option)) {
            session.set_observer_delay(seconds);
        }
    }

    /// The host removes spectator `row`.
    pub fn kick_observer(&self, row: usize) {
        let Some(session) = &self.session else {
            return;
        };
        if let Some(o) = session.room().and_then(|r| r.observers.get(row)) {
            session.kick_observer(&o.id);
        }
    }

    /// The host chooses choice `choice` of the room map's option `row` (D204).
    pub fn choose_option(&self, data: &GameData, row: usize, choice: usize) {
        let Some(session) = &self.session else {
            return;
        };
        let Some(map) = session.room().and_then(|r| data.map(&r.map_id)) else {
            return;
        };
        if let Some(option) = map.options.get(row)
            && let Some((id, _)) = option.choices.get(choice)
        {
            session.set_option(&option.id, id);
        }
    }

    /// Moves this connection between a seat and a spectator place.
    pub fn move_seat(&self) {
        let Some(session) = &self.session else {
            return;
        };
        if session.player().is_some() {
            session.spectate();
        } else if let Some(seat) = session
            .room()
            .and_then(|r| r.slots.iter().find(|s| seat_kind(s) == SeatKind::Open))
        {
            session.take_seat(seat.player);
        }
    }

    pub fn start(&self) {
        if let Some(session) = &self.session {
            session.start_match();
        }
    }
}

/// Teams a lobby offers (the server's `TEAMS`): one for each player (D218).
const TEAMS: u8 = canopy_content::placement::MAX_PLAYERS;

/// The host's seat dropdown, in order: open, closed, then a computer of each level.
const SEAT_OPTIONS: [(SeatKind, Difficulty); 5] = [
    (SeatKind::Open, Difficulty::Normal),
    (SeatKind::Closed, Difficulty::Normal),
    (SeatKind::Ai, Difficulty::Easy),
    (SeatKind::Ai, Difficulty::Normal),
    (SeatKind::Ai, Difficulty::Hard),
];

fn seat_options() -> Vec<String> {
    let mut options = vec![tr!("mp.seat-open"), tr!("mp.seat-closed")];
    options.extend(
        Difficulty::ALL
            .iter()
            .map(|d| crate::text::tr(&format!("skirmish.ai-{}", d.name()))),
    );
    options
}

fn seat_option(seat: &Seat) -> usize {
    let kind = seat_kind(seat);
    let level = if kind == SeatKind::Ai {
        seat.difficulty
    } else {
        Difficulty::Normal
    };
    SEAT_OPTIONS
        .iter()
        .position(|&o| o == (kind, level))
        .unwrap_or(0)
}

/// What holds a seat; servers before lobby seats only name the joined ones.
fn seat_kind(seat: &Seat) -> SeatKind {
    seat.kind.unwrap_or(if seat.name.is_some() {
        SeatKind::Human
    } else {
        SeatKind::Open
    })
}

/// The race a seat plays: its own choice, else the content's default race.
fn seat_race(data: &GameData, seat: &Seat) -> String {
    seat.race
        .clone()
        .unwrap_or_else(|| data.content.rules.default_race.clone())
}

/// The palette colour a seat shows: its choice, else its player number's own.
fn seat_color(seat: &Seat) -> u8 {
    seat.color.unwrap_or(seat.player)
}

/// Colours seat `row` may take: its own and those no other seat taking part has.
fn free_colors(seats: &[Seat], row: usize, count: usize) -> Vec<u8> {
    let taken = seats
        .iter()
        .enumerate()
        .filter(|&(i, s)| i != row && matches!(seat_kind(s), SeatKind::Human | SeatKind::Ai))
        .map(|(_, s)| seat_color(s));
    widgets::free_colors(taken, count)
}
