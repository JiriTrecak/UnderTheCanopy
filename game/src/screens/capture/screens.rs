//! The game's own screens captured: the menus, the campaign, skirmish, multiplayer,
//! feedback, a match with its overlays, and replays.

use super::*;
use crate::campaign::Stored as _;

pub(super) fn sample_mission(portrait: canopy_content::Id) -> canopy_sim::view::MissionView {
    use canopy_sim::mission::state::{Dialogue, ObjectiveState};
    let mut objectives = std::collections::BTreeMap::new();
    objectives.insert("gather".to_string(), ObjectiveState::Completed);
    objectives.insert("scouts".to_string(), ObjectiveState::Active);
    objectives.insert("hollow".to_string(), ObjectiveState::Active);
    objectives.insert("bridge".to_string(), ObjectiveState::Failed);
    canopy_sim::view::MissionView {
        objective: "Find the lost scouts beyond the river".into(),
        objectives,
        dialogue: Some(Dialogue {
            id: 1,
            audience: Default::default(),
            actor: None,
            speaker: "Marshal".into(),
            portrait,
            text: "The scouts went north at dawn and never came back. Gather what amber you can, then follow the river.".into(),
            duration_ticks: 200,
            cinematic: false,
            remaining: 0,
            until: 400,
        }),
        paused: false,
        clicks: false,
        started: true,
        cinema: Default::default(),
        animations: Vec::new(),
        ui: Vec::new(),
        bound: Default::default(),
        hidden_doodads: Vec::new(),
        error: None,
    }
}

pub(super) fn objective(
    id: &str,
    title: &str,
    description: &str,
    optional: bool,
) -> canopy_content::map::Objective {
    canopy_content::map::Objective {
        id: id.into(),
        title: title.into(),
        description: description.into(),
        optional,
    }
}

/// The campaign screens (docs/campaign.md) on the first shipped campaign: choosing one,
/// its screen fresh, a chapter card, a story page revealing and revealed, a mission's
/// loading screen while loading and once loaded, the mission, a won mission moving on to
/// a cinematic's card, the screen part way through, a lost mission's result with Retry,
/// the screen of a finished campaign, and Reset campaign asking and done.
pub(super) fn campaigns(rig: &mut Rig, paths: &Paths) -> Result<()> {
    rig.game.apply(Intent::Open(Screen::Campaigns));
    rig.settle(0.4);
    rig.shoot("campaign")?;
    // A player's campaign when one is installed (`CANOPY_CAPTURE_CAMPAIGNS`), else the first.
    let Some(campaign) = rig.game.data.as_ref().and_then(|d| {
        d.campaigns
            .iter()
            .find(|c| c.origin == canopy_content::campaign::Origin::Player)
            .or(d.campaigns.first())
            .cloned()
    }) else {
        rig.game.apply(Intent::Back);
        return Ok(());
    };
    let id = campaign.id().to_string();
    let open = |rig: &mut Rig| {
        rig.game.apply(Intent::Open(Screen::Campaign {
            campaign: id.clone(),
        }));
        rig.settle(0.5);
    };
    open(rig);
    rig.shoot("campaign-new")?;
    // Straight through from the start: the cards, then the first mission.
    rig.game.continue_campaign(&id);
    rig.settle(0.4);
    let steps = &campaign.campaign.steps;
    for _ in 0..steps.len() {
        match rig.game.flow.screen().clone() {
            Screen::Step { step, .. } => {
                let kind = steps[step].kind();
                rig.settle(0.6);
                rig.shoot(&format!("card-{kind}-{step}-reveal"))?;
                rig.settle(2.6);
                rig.shoot(&format!("card-{kind}-{step}"))?;
                // Through every page of a story.
                while matches!(rig.game.flow.screen(), Screen::Step { step: s, .. } if *s == step) {
                    rig.game.card_next();
                    rig.settle(0.4);
                }
            }
            _ => break,
        }
    }
    if matches!(rig.game.flow.screen(), Screen::Loading) {
        rig.frame();
        rig.shoot("loading-mission")?;
        rig.until("the mission", Duration::from_secs(180), |g| {
            g.loading.as_ref().is_some_and(|l| l.ready())
        })?;
        rig.settle(0.5);
        rig.shoot("loading-mission-ready")?;
        rig.game.begin_loaded();
        rig.until("the match", Duration::from_secs(60), |g| g.flow.in_match())?;
        rig.settle(3.0);
        rig.shoot("mission")?;
        // Won: progress is saved and the campaign moves on by itself.
        let outcome = canopy_sim::state::Outcome {
            winner: Some(canopy_content::placement::Owner::Player(0)),
            defeated: Vec::new(),
        };
        if let Some(playing) = &mut rig.game.playing {
            playing.outcome = Some(outcome.clone());
        }
        rig.game.decided(Some(outcome), false);
        rig.until("the next step", Duration::from_secs(20), |g| {
            !g.flow.in_match() && !matches!(g.flow.screen(), Screen::Loading)
        })?;
        rig.settle(2.2);
        rig.shoot("after-victory")?;
    }
    // The campaign screen part way through.
    rig.game.apply(Intent::Proceed(Screen::Campaign {
        campaign: id.clone(),
    }));
    rig.settle(0.6);
    rig.shoot("campaign-progress")?;
    // A lost mission: its result offers Retry.
    let first_mission = steps.iter().position(|s| s.mission().is_some());
    if let Some(step) = first_mission {
        rig.game.run_step(&id, step, false);
        rig.until("the mission", Duration::from_secs(180), |g| {
            g.loading.as_ref().is_some_and(|l| l.ready())
        })?;
        rig.game.begin_loaded();
        rig.until("the match", Duration::from_secs(60), |g| g.flow.in_match())?;
        rig.settle(1.0);
        let outcome = canopy_sim::state::Outcome {
            winner: None,
            defeated: vec![canopy_content::placement::Owner::Player(0)],
        };
        if let Some(playing) = &mut rig.game.playing {
            playing.outcome = Some(outcome.clone());
        }
        rig.game.decided(Some(outcome), false);
        rig.settle(0.4);
        rig.shoot("result-mission-failed")?;
        rig.game.apply(Intent::LeaveMatch);
        rig.settle(0.4);
    }
    // A finished campaign: every step listed, nothing next.
    let mut done = crate::campaign::Progress::load(paths, &id);
    for step in 0..steps.len() {
        done.finish(&campaign.campaign, step);
    }
    done.save(paths, &id)?;
    rig.game.apply(Intent::Back);
    rig.settle(0.3);
    open(rig);
    rig.shoot("campaign-complete")?;
    // Reset campaign asks first, then leaves the campaign as never played.
    rig.game.ask_reset(&id);
    rig.settle(0.3);
    rig.shoot("campaign-reset-ask")?;
    rig.click("dialog.confirm");
    rig.settle(0.3);
    rig.shoot("campaign-reset")?;
    if crate::campaign::Progress::load(paths, &id).started() {
        anyhow::bail!("reset campaign left progress behind");
    }
    rig.game.apply(Intent::Back);
    rig.game.apply(Intent::Back);
    rig.settle(0.3);
    Ok(())
}

/// Answers the updater's requests from a script (the captures never reach the network).
pub(super) struct Scripted(
    std::rc::Rc<std::cell::RefCell<std::collections::VecDeque<crate::update::Event>>>,
);

impl crate::update::Backend for Scripted {
    fn check(&mut self) {}
    fn changelog(&mut self, _: canopy_release::Version) {}
    fn download(&mut self, _: &crate::update::Offer) {}
    fn install(&mut self, _: &Path) {}
    fn relaunch(&mut self) -> Result<(), String> {
        Err("captures do not restart".into())
    }
    fn blocker(&self, _: &crate::update::Offer) -> Option<String> {
        None
    }
    fn poll(&mut self) -> Option<crate::update::Event> {
        self.0.borrow_mut().pop_front()
    }
}

/// The release plaque in each update state, What's new with a short and a long history
/// (the whole bundled log, as an installed copy of its newest release shows it), its
/// gallery, and the update details. Updates are scripted (`-sample`: an offered version
/// one patch above the installed one, with the newest logged release's notes).
pub(super) fn releases(rig: &mut Rig) -> Result<()> {
    use crate::screens::releases::View;
    use crate::update::{Event, Offer, Updater, history};
    let queue = std::rc::Rc::new(std::cell::RefCell::new(std::collections::VecDeque::new()));
    rig.game.updater = Updater::new(Box::new(Scripted(queue.clone())));
    let send = |rig: &mut Rig, event: Event| {
        queue.borrow_mut().push_back(event);
        rig.settle(0.1);
    };
    // The plaque: checking, latest, check unavailable.
    rig.game.updater.check();
    rig.settle(0.1);
    rig.shoot("main-menu-checking")?;
    send(rig, Event::Checked(Ok(None)));
    rig.shoot("main-menu-latest")?;
    rig.game.updater.check();
    send(rig, Event::Checked(Err("offline".into())));
    rig.shoot("main-menu-check-unavailable")?;

    // What's new: this copy's history.
    rig.game.open_releases(View::Notes);
    rig.settle(0.3);
    rig.shoot("whats-new")?;
    rig.game.close_releases();
    // The whole log as its newest release's copy shows it, then the release with images.
    let log = history::log();
    let newest = log.releases.iter().map(|r| r.version).max();
    if let Some(newest) = newest {
        rig.game.releases.set_history(log.history(newest), newest);
        rig.game.open_releases(View::Notes);
        rig.settle(0.3);
        rig.shoot("whats-new-history")?;
        let illustrated = log
            .history(newest)
            .iter()
            .position(|r| r.changes.images.as_ref().is_some_and(|i| !i.is_empty()));
        if let Some(i) = illustrated {
            rig.game.releases.select(i);
            rig.settle(1.5);
            rig.shoot("whats-new-gallery")?;
            // Scrolled into the notes.
            wheel(rig, "releases/main", -12.0);
            rig.shoot("whats-new-notes")?;
            rig.game.releases.open_viewer(&rig.game.updater, 0);
            rig.settle(0.3);
            rig.shoot("whats-new-image")?;
        }
        rig.game.close_releases();
        rig.game.close_releases();
        rig.game
            .releases
            .set_history(history::installed_history(), history::installed());
    }

    // Updates: the details while checking, up to date, failed, offered, downloading and
    // ready; the plaque with an update.
    rig.game.updater.check();
    rig.game.open_releases(View::Updates);
    rig.settle(0.2);
    rig.shoot("updates-checking")?;
    send(rig, Event::Checked(Ok(None)));
    rig.shoot("updates-current")?;
    rig.game.updater.check();
    send(rig, Event::Checked(Err("offline".into())));
    rig.shoot("updates-check-unavailable")?;
    let installed = history::installed();
    let offered = canopy_release::Version {
        patch: installed.patch + 1,
        ..installed
    };
    let offer = Offer {
        version: offered,
        notes: log
            .releases
            .first()
            .map(|r| r.plain_notes())
            .unwrap_or_default(),
        package: None,
    };
    rig.game.updater.check();
    send(rig, Event::Checked(Ok(Some(offer.clone()))));
    rig.shoot("updates-available-plain-sample")?;
    if let Some(entry) = log.releases.first() {
        let mut entry = entry.clone();
        entry.version = offered;
        entry.title = format!("Sample update: {}", entry.title);
        send(rig, Event::Changelog(offered, Some(entry)));
        rig.settle(0.3);
        rig.shoot("updates-available-sample")?;
    }
    rig.game.updater.download();
    send(rig, Event::Started(Some(412 * 1024 * 1024)));
    send(rig, Event::Received(157 * 1024 * 1024));
    rig.shoot("updates-downloading-sample")?;
    send(
        rig,
        Event::Downloaded(Ok(PathBuf::from("/nonexistent/sample.tar.gz"))),
    );
    rig.shoot("updates-ready-sample")?;
    rig.game.close_releases();
    rig.settle(0.1);
    rig.shoot("main-menu-update-available-sample")?;
    // Back to a quiet updater for the remaining captures.
    rig.game.offline_updates();
    Ok(())
}

/// Turns the wheel over a node's centre.
pub(super) fn wheel(rig: &mut Rig, path: &str, lines: f32) {
    let ui = &mut rig.game.host.ui;
    if let Some(r) = ui.find(path).and_then(|id| ui.rect(id)) {
        ui.input(&canopy_ui::InputEvent::PointerMoved {
            x: r.x + r.w * 0.5,
            y: r.y + r.h * 0.5,
        });
        ui.input(&canopy_ui::InputEvent::Wheel { x: 0.0, y: lines });
    }
    rig.settle(0.1);
}

pub(super) fn settings_tabs(rig: &mut Rig) -> Result<()> {
    use crate::screens::settings_ui::Tab;
    rig.game.open_settings();
    rig.settle(0.2);
    rig.shoot("settings-graphics")?;
    for (tab, name) in [
        (Tab::Audio, "settings-audio"),
        (Tab::Interface, "settings-interface"),
        (Tab::Gameplay, "settings-gameplay"),
    ] {
        rig.game.settings_ui.tab = tab;
        rig.settle(0.1);
        rig.shoot(name)?;
    }
    // A refused rebinding (the key is taken), then one waiting for a key.
    rig.game.settings_ui.tab = Tab::Keys;
    let catalog = crate::settings::keys::catalog();
    rig.game.settings_ui.capturing = Some("interface.gameMenu".into());
    let _ = rig.game.settings_ui.capture(
        &mut rig.game.settings,
        &catalog,
        crate::settings::Chord::parse("KeyR"),
    );
    rig.game.settings_ui.capturing = Some("interface.toggleHud".into());
    rig.settle(0.1);
    rig.shoot("settings-keys")?;
    rig.game.settings_ui.capturing = None;
    rig.game.settings_ui.tab = Tab::Network;
    rig.settle(0.1);
    rig.shoot("settings-network")?;
    rig.game.settings_ui.tab = Tab::Graphics;
    rig.game.close_settings();
    Ok(())
}

pub(super) fn skirmish(rig: &mut Rig) -> Result<()> {
    // The largest map, a team game with the player on the second start.
    rig.game.apply(Intent::Open(Screen::Skirmish));
    let data = rig.game.data.clone().context("booted")?;
    let maps = crate::screens::skirmish::Skirmish::maps(&data);
    let largest = maps
        .iter()
        .enumerate()
        .max_by_key(|(_, m)| m.starts.len())
        .map_or(0, |(i, _)| i);
    rig.game.skirmish.choose_map(&data, largest);
    if rig.game.skirmish.slots.len() >= 4 {
        rig.game.skirmish.set_human(1, true);
        for (i, team) in [(0, 0), (1, 0), (2, 1), (3, 1)] {
            rig.game.skirmish.slots[i].team = Some(team);
        }
        rig.game.skirmish.slots[3].difficulty = canopy_sim::Difficulty::Hard;
    }
    rig.settle(0.4);
    rig.shoot("skirmish")?;
    // A dropdown open.
    if let Some(id) = rig.game.host.ui.find("skirmish/players/0/race")
        && let Some(r) = rig.game.host.ui.rect(id)
    {
        let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
        rig.game
            .host
            .ui
            .input(&canopy_ui::InputEvent::PointerMoved { x, y });
        for pressed in [true, false] {
            rig.game
                .host
                .ui
                .input(&canopy_ui::InputEvent::PointerButton {
                    button: canopy_ui::PointerButton::Primary,
                    pressed,
                });
        }
        rig.settle(0.1);
        rig.shoot("skirmish-race-select")?;
        for pressed in [true, false] {
            rig.game.host.ui.input(&canopy_ui::InputEvent::Key {
                key: canopy_ui::Key::Escape,
                pressed,
                repeat: false,
            });
        }
    }
    // A map with options (D204): their dropdowns under the players.
    if let Some(i) = maps.iter().position(|m| !m.options.is_empty()) {
        rig.game.skirmish.choose_map(&data, i);
        rig.settle(0.4);
        rig.shoot("skirmish-options")?;
    }
    rig.game.apply(Intent::Back);
    Ok(())
}

/// The multiplayer list and a lobby against a real server, when one is named.
pub(super) fn multiplayer(rig: &mut Rig) -> Result<()> {
    use canopy_net::wire::CreateRoom;
    let server = std::env::var(canopy_net::server::ENV).ok();
    let mut other = None;
    if let Some(text) = &server {
        let address = canopy_net::ServerAddress::parse(text)?;
        let net = canopy_net::Net::new(address)?;
        let data = rig.game.data.clone().context("booted")?;
        let map = data
            .skirmish_maps()
            .max_by_key(|m| m.starts.len())
            .context("a map")?;
        let bytes = map.identity()?;
        let joined = net
            .create_room(&CreateRoom {
                name: "Bo's lobby".into(),
                map_id: map.id().into(),
                map_revision: crate::screens::multiplayer::map_revision(&bytes),
                slot_count: 3,
                guest_name: "Bo".into(),
                player_id: "Bo".into(),
                protocol: canopy_net::wire::PROTOCOL,
            })
            .wait()?;
        let session = net.enter(&joined);
        other = Some((net, session));
    }
    rig.game.apply(Intent::Open(Screen::Multiplayer));
    rig.settle(if server.is_some() { 1.5 } else { 3.0 });
    rig.shoot("multiplayer")?;
    rig.game.mp.tab = crate::screens::multiplayer::Tab::Create;
    rig.settle(0.2);
    rig.shoot("multiplayer-create")?;
    rig.game.mp.tab = crate::screens::multiplayer::Tab::Find;
    rig.settle(0.2);
    if server.is_some() && !rig.game.mp.rooms.is_empty() {
        let data = rig.game.data.clone().context("booted")?;
        rig.game.mp.go(
            &data.skirmish_maps().collect::<Vec<_>>(),
            PLAYER,
            "capture-player",
            canopy_net::wire::Role::Player,
        );
        rig.until("the lobby", Duration::from_secs(20), |g| {
            *g.flow.screen() == Screen::Lobby
        })?;
        rig.settle(2.5);
        rig.shoot("lobby")?;
        rig.game.apply(Intent::Back);
        rig.settle(0.3);
    }
    if let Some((net, mut session)) = other {
        session.close();
        lobby_host(rig, &net)?;
    }
    rig.game.apply(Intent::Back);
    rig.settle(0.2);
    Ok(())
}

/// The host's lobby on the largest map: a computer seat on team 1 with the host, a
/// closed seat, and a second player who joined.
pub(super) fn lobby_host(rig: &mut Rig, net: &canopy_net::Net) -> Result<()> {
    use canopy_net::wire::{JoinRoom, Role};
    let data = rig.game.data.clone().context("booted")?;
    let maps: Vec<_> = data.skirmish_maps().collect();
    let (index, map) = maps
        .iter()
        .enumerate()
        .max_by_key(|(_, m)| m.starts.len())
        .context("a map")?;
    rig.game.mp.tab = crate::screens::multiplayer::Tab::Create;
    rig.game.mp.selected_map = index;
    rig.game.mp.seats = map.starts.len().saturating_sub(2);
    rig.game
        .mp
        .go(&maps, PLAYER, "capture-player", Role::Player);
    rig.until("the hosted lobby", Duration::from_secs(20), |g| {
        *g.flow.screen() == Screen::Lobby && g.mp.room().is_some()
    })?;
    let id = rig.game.mp.room().context("a room")?.id.clone();
    let data = rig.game.data.clone().context("game data")?;
    let colors = rig.game.palette.len();
    rig.game
        .mp
        .choose(&data, SeatField::Controller, 1, 2, colors);
    rig.game
        .mp
        .choose(&data, SeatField::Controller, 3, 1, colors);
    rig.settle(0.5);
    rig.game.mp.choose(&data, SeatField::Team, 1, 0, colors);
    let joined = net
        .join_room(
            &id,
            &JoinRoom {
                guest_name: "Bo".into(),
                role: Role::Player,
                player_id: "Bo".into(),
                protocol: canopy_net::wire::PROTOCOL,
            },
        )
        .wait()?;
    let mut guest = net.enter(&joined);
    rig.settle(2.5);
    rig.shoot("lobby-host")?;
    guest.close();
    rig.game.apply(Intent::Back);
    rig.settle(0.3);
    Ok(())
}

/// A skirmish match: loading, the match, overlays, its menu, saves, a confirmation and
/// the result.
/// Starts a skirmish on the first map, the player against computer players.
pub(super) fn start_skirmish(rig: &mut Rig) -> Result<()> {
    let data = rig.game.data.clone().context("booted")?;
    rig.game.apply(Intent::Open(Screen::Skirmish));
    rig.game.skirmish.choose_map(&data, 0);
    rig.game.skirmish.set_human(0, true);
    for slot in &mut rig.game.skirmish.slots {
        slot.team = None;
    }
    rig.game.start_skirmish();
    rig.settle(0.15);
    Ok(())
}

/// Opens the feedback form as the window does: the next frame, drawn without the form
/// and the game menu, becomes its screenshot (also written as `<name>.jpg`).
pub(super) fn open_feedback(rig: &mut Rig, action: &str, name: &str) -> Result<()> {
    rig.click(action);
    rig.frame();
    anyhow::ensure!(rig.game.grab_due(), "the form asks for a screenshot");
    let (view, ui_view) = (rig.target.view.clone(), rig.target.ui_view.clone());
    let mut ctx = Ctx {
        gpu: &rig.gpu,
        renderer: &mut rig.renderer,
        window: None,
        size: rig.size,
        scale: rig.scale,
    };
    rig.game.render(&mut ctx, &view, &ui_view);
    rig.game.grab(&rig.gpu, &rig.target.texture);
    rig.until("the screenshot", Duration::from_secs(20), |g| {
        !g.feedback.grab.busy()
    })?;
    let shot = rig.game.feedback.form.shot().context("a screenshot")?;
    let path = rig.out.join(format!("{name}.jpg"));
    std::fs::write(&path, &shot.jpeg)?;
    println!("wrote {}", path.display());
    Ok(())
}

pub(super) fn describe(rig: &mut Rig, category: crate::feedback::Category, text: &str) {
    rig.game.feedback.form.category = category;
    rig.game.feedback.form.description = text.into();
    rig.game.feedback.form.fill(&mut rig.game.host.ui);
}

/// The feedback form over the main menu, and a report going out: saved for later when
/// the server cannot be reached, sent when `CANOPY_MATCH_SERVER` names a local server.
/// Captures never send to the deployed server.
pub(super) fn feedback_menu(rig: &mut Rig) -> Result<()> {
    use crate::feedback::Category;
    use crate::screens::feedback::Phase;
    let local = std::env::var(canopy_net::server::ENV)
        .ok()
        .filter(|s| !s.trim().is_empty());
    open_feedback(rig, "menu.feedback", "feedback-screenshot-menu")?;
    rig.settle(0.2);
    rig.shoot("feedback-main-menu")?;
    describe(
        rig,
        Category::Idea,
        "Let me queue research from the building's tooltip",
    );
    rig.settle(0.1);
    rig.shoot("feedback-main-menu-filled")?;
    // Nothing listens there: the report is saved for later.
    rig.game.feedback.server = Some("http://127.0.0.1:9".into());
    rig.click("fb.submit");
    anyhow::ensure!(
        matches!(rig.game.feedback.form.phase, Phase::Sending { .. }),
        "the report goes out"
    );
    rig.shoot("feedback-sending")?;
    rig.until("the report saved for later", Duration::from_secs(30), |g| {
        g.feedback.form.phase == Phase::Queued
    })?;
    rig.settle(0.1);
    rig.shoot("feedback-queued")?;
    anyhow::ensure!(
        crate::feedback::Outbox::new(&rig.game.paths.user)
            .waiting()
            .len()
            == 1,
        "the report waits in the outbox"
    );
    rig.click("fb.close");
    if let Some(server) = local {
        rig.game.feedback.server = Some(server);
        open_feedback(rig, "menu.feedback", "feedback-screenshot-menu-2")?;
        describe(rig, Category::Bug, "The menu music stops after a match");
        rig.click("fb.submit");
        rig.until("the report sent", Duration::from_secs(30), |g| {
            matches!(g.feedback.form.phase, Phase::Sent { .. })
        })?;
        rig.settle(0.1);
        rig.shoot("feedback-sent")?;
        rig.click("fb.close");
    }
    rig.game.feedback.server = None;
    rig.settle(0.2);
    Ok(())
}

/// The feedback form over a match (opened from the game menu, which stays under it).
pub(super) fn feedback_match(rig: &mut Rig) -> Result<()> {
    open_feedback(rig, "gm.feedback", "feedback-screenshot-match")?;
    rig.until("the match's files", Duration::from_secs(30), |g| {
        g.feedback.form.files_ready()
    })?;
    anyhow::ensure!(
        rig.game.feedback.form.files().replay.is_some(),
        "the replay of the match is attached"
    );
    describe(
        rig,
        crate::feedback::Category::Bug,
        "Workers stop gathering when the tree next to the hall falls",
    );
    rig.settle(0.2);
    rig.shoot("feedback-match")?;
    rig.click("fb.cancel");
    anyhow::ensure!(
        rig.game.flow.top() == Some(Overlay::GameMenu),
        "back to the game menu"
    );
    rig.settle(0.1);
    Ok(())
}

pub(super) fn a_match(rig: &mut Rig) -> Result<()> {
    let mine = match_hud(rig)?;
    mission_hud(rig)?;
    game_menu(rig, &mine)?;
    results(rig)
}

/// The match, its HUD with a selection and chat, and the interface hidden; the units
/// selected (control group 1).
fn match_hud(rig: &mut Rig) -> Result<Vec<u32>> {
    start_skirmish(rig)?;
    rig.shoot("loading")?;
    rig.until("the match", Duration::from_secs(180), |g| g.flow.in_match())?;
    rig.settle(3.0);
    rig.shoot("match")?;
    // The play HUD with the player's units selected and kept as control group 1.
    let mine: Vec<u32> = rig.game.playing.as_ref().map_or_else(Vec::new, |p| {
        let k = p.game.play.knowledge();
        k.view
            .entities
            .iter()
            .filter(|e| k.controlled(e) && k.is_unit(e))
            .map(|e| e.id().0)
            .collect()
    });
    anyhow::ensure!(!mine.is_empty(), "the player has units");
    if let Some(p) = &mut rig.game.playing {
        p.game.play.select(mine.clone(), None);
        p.game.play.groups.assign(0, &mine);
    }
    rig.settle(0.3);
    rig.shoot("match-selection")?;
    if let Some(playing) = &mut rig.game.playing {
        for (player, name, text) in [
            (1, "Bo", "glhf!"),
            (0, PLAYER, "you too, see you at the river"),
        ] {
            playing.hear(&canopy_net::wire::ChatMessage {
                name: name.into(),
                player: Some(player),
                text: text.into(),
            });
        }
    }
    rig.settle(0.1);
    rig.shoot("match-chat")?;
    // Alt+Z hides the interface; the game menu brings it back.
    if let Some(p) = &mut rig.game.playing {
        p.game.play.interface_hidden = true;
    }
    rig.settle(0.1);
    rig.shoot("match-interface-hidden")?;
    rig.game.apply(Intent::Show(Overlay::GameMenu));
    rig.settle(0.1);
    rig.game.apply(Intent::Back);
    rig.settle(0.1);
    anyhow::ensure!(
        rig.game
            .playing
            .as_ref()
            .is_some_and(|p| !p.game.play.interface_hidden),
        "the game menu brings the interface back"
    );
    Ok(mine)
}

/// The mission HUD and a cinematic line over the match, from a sample mission state.
fn mission_hud(rig: &mut Rig) -> Result<()> {
    let data = rig.game.data.clone().context("booted")?;
    // The mission HUD with a sample mission state.
    let mut hud = MissionHud::new(vec![
        objective("gather", "Gather 200 amber", "", false),
        objective(
            "scouts",
            "Find the lost scouts",
            "They went north at dawn. Follow the river past the old ford.",
            false,
        ),
        objective(
            "hollow",
            "Clear the beetle hollow",
            "A nest east of camp.",
            true,
        ),
        objective("bridge", "Keep the bridge standing", "", false),
    ]);
    // The finished objectives listed (the old `<details>` opened).
    hud.history_open = true;
    // The portrait of the content's default starting hero.
    let rules = &data.content.rules;
    let hero = rules
        .race(&rules.default_race)
        .map_or(&rules.starting_setup, |p| p.starting_setup)
        .hero
        .as_ref()
        .map(|h| h.default.clone())
        .context("a starting hero")?;
    let mission = sample_mission(hero);
    let view_h = rig.size[1] as f32 / rig.scale;
    rig.frame();
    let hud_top = rig
        .game
        .host
        .ui
        .find("hud/dock")
        .and_then(|d| rig.game.host.ui.rect(d))
        .map(|r| r.y / rig.scale);
    hud.hud_top = hud_top;
    rig.game.host.ui.show("mission-hud", true);
    for _ in 0..3 {
        hud.show(
            &mut rig.game.host,
            &rig.gpu,
            &data,
            Some(&mission),
            0,
            false,
            0.016,
            view_h,
        );
        rig.game.prepare_ui(&rig.gpu, &mut rig.renderer, 1.0);
    }
    rig.shoot_as_is("mission-hud-sample")?;
    let mut cinematic = mission.clone();
    if let Some(d) = &mut cinematic.dialogue {
        d.cinematic = true;
        d.remaining = 80;
    }
    for _ in 0..60 {
        hud.show(
            &mut rig.game.host,
            &rig.gpu,
            &data,
            Some(&cinematic),
            0,
            false,
            0.016,
            view_h,
        );
        rig.game.prepare_ui(&rig.gpu, &mut rig.renderer, 1.0);
    }
    rig.shoot_as_is("mission-cinematic-sample")?;
    Ok(())
}

/// A connection problem, the game menu and its save page, the saves, a loaded save,
/// leaving and the confirmation.
fn game_menu(rig: &mut Rig, mine: &[u32]) -> Result<()> {
    // A connection problem as a networked match shows it.
    rig.game.match_menu.problem = Some((
        "Out of sync".into(),
        "The players' games disagreed at beat 4120, so the match cannot continue. This is a bug; the log has the details.".into(),
    ));
    rig.settle(0.1);
    rig.shoot("match-desync")?;
    rig.game.match_menu.problem = None;

    rig.game.apply(Intent::Show(Overlay::GameMenu));
    rig.game.match_menu.page = MenuPage::Main;
    rig.settle(0.2);
    rig.shoot("game-menu")?;
    feedback_match(rig)?;
    rig.click("gm.save");
    crate::screens::widgets::text(
        &mut rig.game.host.ui,
        "game-menu/save-page/name",
        "Before the river crossing",
    );
    rig.settle(0.1);
    rig.shoot("game-menu-save")?;
    rig.game.save_game();
    rig.game.save_game_named("An opening");
    rig.settle(0.1);
    rig.shoot("game-menu-saved")?;
    rig.game.open_saves();
    rig.settle(0.1);
    rig.shoot("saves")?;
    // Loading the save continues the match with its camera and control groups.
    let saved = rig
        .game
        .saves
        .list
        .iter()
        .find(|m| m.name == "An opening")
        .map(|m| m.id.clone())
        .context("the save is listed")?;
    rig.game.load_save(&saved);
    rig.until("the loaded match", Duration::from_secs(180), |g| {
        g.flow.in_match() && g.playing.is_some()
    })?;
    rig.settle(1.5);
    let groups = rig
        .game
        .playing
        .as_ref()
        .map(|p| p.game.play.groups.get(0).to_vec());
    anyhow::ensure!(
        groups.as_deref() == Some(mine),
        "control group 1 comes back with the save: {groups:?}"
    );
    rig.shoot("match-loaded")?;
    rig.game.apply(Intent::Show(Overlay::GameMenu));
    rig.game.match_menu.page = MenuPage::Main;
    rig.click("gm.exit");
    rig.settle(0.1);
    rig.shoot("game-menu-leave")?;
    rig.click("gm.page-back");
    rig.game.apply(Intent::Back);
    // The generic confirmation, as deleting a save asks it.
    rig.game.open_saves();
    let first = rig.game.saves.list.first().cloned();
    if let Some(meta) = first {
        rig.game.ask(crate::screens::dialog::Dialog {
            ask: crate::screens::dialog::Ask::DeleteSave(meta.id.clone()),
            title: "Delete this save?".into(),
            body: format!("“{}” is removed for good.", meta.name),
            confirm: "Delete".into(),
        });
        rig.settle(0.1);
        rig.shoot("confirm-delete")?;
        rig.game.dialog = None;
        rig.game.apply(Intent::Back);
    }
    rig.game.apply(Intent::Back);
    Ok(())
}

/// The result: a surrender, then a decided match with its replay saved.
fn results(rig: &mut Rig) -> Result<()> {
    // The result: a surrender, then a decided match.
    rig.game.decided(None, true);
    rig.settle(0.3);
    rig.shoot("result-defeat")?;
    let outcome = canopy_sim::state::Outcome {
        winner: Some(canopy_content::placement::Owner::Player(0)),
        defeated: vec![canopy_content::placement::Owner::Player(1)],
    };
    if let Some(playing) = &mut rig.game.playing {
        playing.outcome = Some(outcome.clone());
    }
    rig.game.decided(Some(outcome), false);
    rig.settle(0.2);
    rig.shoot("result-victory")?;
    rig.click("result.save-replay");
    rig.settle(0.2);
    anyhow::ensure!(
        matches!(rig.game.match_menu.replay_saved, Some(Ok(_))),
        "the replay is saved: {:?}",
        rig.game.match_menu.replay_saved
    );
    rig.shoot("result-replay-saved")?;
    rig.game.apply(Intent::LeaveMatch);
    rig.settle(0.2);
    replays(rig)?;
    rig.game.apply(Intent::Back);
    rig.settle(0.2);
    rig.game.apply(Intent::Back);
    rig.settle(0.2);
    Ok(())
}

/// The replays (D60): the list with an entry from another game version, the viewer with
/// its bar, the statistics panel, one player's vision, the timeline dragged and a jump,
/// and a replay out of sync. Starts on the skirmish screen after a match was left (its
/// replay is the last match), ends there.
pub(super) fn replay_library(rig: &mut Rig) -> Result<()> {
    use crate::replay::library::LAST_MATCH;
    let library = rig.game.replays.library.clone();
    let last = library
        .list()
        .into_iter()
        .find(|e| e.name == LAST_MATCH)
        .context("the last match is kept")?;
    let mut old = crate::replay::format::Replay::read(&last.path)?;
    // As another version of the game recorded it.
    old.header.game_version = "0.3.5".into();
    old.header.identity.content_digest = "0".repeat(64);
    old.header.recorded_at -= 86_400_000;
    let old_name = library.write(&old, &format!("{} from last week", old.header.map_name))?;
    // A replay whose recorded fingerprints no longer match from its second one.
    let mut changed = crate::replay::format::Replay::read(&last.path)?;
    match changed.body.fingerprints.get_mut(1) {
        Some(f) => f.1 ^= 1,
        // A short match: a fingerprint of its own that cannot match.
        None => changed.body.fingerprints = vec![(changed.header.start_tick + 40, 0)],
    }
    changed.header.recorded_at -= 3_600_000;
    let changed_name = library.write(&changed, "Out of sync sample")?;
    rig.game.apply(Intent::Open(Screen::Replays));
    rig.settle(0.4);
    let index = |g: &Game, name: &str| g.replays.entries.iter().position(|e| e.name == name);
    rig.game.replays.selected = index(&rig.game, LAST_MATCH).context("listed")?;
    rig.settle(0.2);
    rig.shoot("replays")?;
    rig.game.replays.selected = index(&rig.game, &old_name).context("listed")?;
    rig.settle(0.2);
    rig.shoot("replays-incompatible")?;
    anyhow::ensure!(
        rig.game
            .replays
            .watchable(rig.game.data.as_ref().context("data")?)
            .is_err(),
        "another version's replay cannot be watched"
    );
    // Watching the last match.
    rig.game.replays.selected = index(&rig.game, LAST_MATCH).context("listed")?;
    rig.game.watch_selected();
    rig.until("the replay", Duration::from_secs(180), |g| {
        g.flow.in_match() && g.playing.as_ref().is_some_and(|p| p.watching.is_some())
    })?;
    rig.settle(4.0);
    rig.shoot("replay-viewer")?;
    rig.game.replay_ui.details = true;
    rig.settle(0.3);
    rig.shoot("replay-statistics")?;
    rig.game.replay_ui.tab = 2;
    rig.settle(0.2);
    rig.shoot("replay-units-lost")?;
    rig.game.replay_ui.tab = 3;
    rig.settle(0.2);
    rig.shoot("replay-production")?;
    rig.game.replay_ui.details = false;
    let first = rig
        .game
        .playing
        .as_ref()
        .and_then(|p| p.names.first().map(|(slot, _)| *slot));
    if let Some(p) = &mut rig.game.playing {
        p.game.set_vision(first);
    }
    rig.settle(1.0);
    rig.shoot("replay-vision-player")?;
    if let Some(p) = &mut rig.game.playing {
        p.game.set_vision(None);
    }
    // The timeline held at 60 % (its preview), then the jump made.
    rig.game.replay_ui.drag = Some(0.6);
    rig.settle(0.2);
    rig.shoot("replay-scrub")?;
    rig.game.replay_ui.drag = None;
    let live = rig
        .game
        .playing
        .as_ref()
        .and_then(|p| p.status().replay)
        .context("a replay's transport")?;
    let target = live.start + (live.end - live.start) * 3 / 5;
    if let Some(p) = &rig.game.playing {
        p.game.sim().control(crate::sim::Control::Seek(target));
    }
    rig.until("the jump", Duration::from_secs(30), |g| {
        g.playing
            .as_ref()
            .and_then(|p| p.status().replay)
            .and_then(|r| r.last_seek)
            .is_some()
    })?;
    rig.settle(1.0);
    rig.shoot("replay-seeked")?;
    rig.game.apply(Intent::LeaveMatch);
    rig.until("the replays", Duration::from_secs(30), |g| {
        matches!(g.flow.screen(), Screen::Replays)
    })?;
    // The replay out of sync: the notice and the timeline's mark.
    rig.game.replays.refresh();
    rig.game.replays.selected = index(&rig.game, &changed_name).context("listed")?;
    rig.game.watch_selected();
    rig.until("the replay out of sync", Duration::from_secs(180), |g| {
        g.playing
            .as_ref()
            .and_then(|p| p.status().replay)
            .is_some_and(|r| r.desync.is_some())
    })?;
    rig.settle(1.0);
    rig.shoot("replay-out-of-sync")?;
    rig.game.apply(Intent::LeaveMatch);
    rig.until("the replays", Duration::from_secs(30), |g| {
        matches!(g.flow.screen(), Screen::Replays)
    })?;
    rig.settle(0.3);
    Ok(())
}

/// Loading a save from the main menu.
pub(super) fn saves(rig: &mut Rig) -> Result<()> {
    rig.game.open_saves();
    rig.settle(0.2);
    rig.shoot("saves-main-menu")
}

/// The feedback form over the main menu and over a match.
pub(super) fn feedback(rig: &mut Rig) -> Result<()> {
    feedback_menu(rig)?;
    start_skirmish(rig)?;
    rig.until("the match", Duration::from_secs(180), |g| g.flow.in_match())?;
    rig.settle(3.0);
    rig.game.apply(Intent::Show(Overlay::GameMenu));
    rig.settle(0.2);
    feedback_match(rig)
}

/// A minute and a half of a match at 8×, its result with the replay saved, then the
/// replays screen and the viewer.
pub(super) fn replays(rig: &mut Rig) -> Result<()> {
    start_skirmish(rig)?;
    rig.until("the match", Duration::from_secs(180), |g| g.flow.in_match())?;
    if let Some(p) = &rig.game.playing {
        p.game.sim().control(crate::sim::Control::Speed(8.0));
    }
    rig.settle(12.0);
    // The result offers the replay.
    let outcome = canopy_sim::state::Outcome {
        winner: Some(canopy_content::placement::Owner::Player(0)),
        defeated: vec![canopy_content::placement::Owner::Player(1)],
    };
    if let Some(playing) = &mut rig.game.playing {
        playing.outcome = Some(outcome.clone());
    }
    rig.game.decided(Some(outcome), false);
    rig.settle(0.2);
    rig.click("result.save-replay");
    rig.settle(0.2);
    rig.shoot("result-replay-saved")?;
    rig.game.apply(Intent::LeaveMatch);
    rig.settle(0.3);
    replay_library(rig)
}
