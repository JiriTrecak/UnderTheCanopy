//! Plays a mission headless with its autoplay plan (`autoplay.lua`, docs/campaign.md
//! "Autoplay") steering player 1, as its campaign starts it (the tech up to the mission,
//! the hero level cap; no carried heroes), and prints the plan's lines, the objectives,
//! the time and the outcome. Scenes play out in full (the plan waits through them).
//!
//! ```text
//! just autoplay hollow-brood               # a mission of a shipped campaign, by map or step id
//! just autoplay path/to/mission.utcm       # any mission map with a plan
//! just campaign-test                       # every shipped mission with a plan (--all)
//! ```
//!
//! Options: `--seed <n>` (1), `--minutes <n>` (60, the limit), `--talk` (the mission's
//! lines too), `--plan <file>` (play another plan on the map, to try changes), `--verify`
//! (replays the run's commands in a fresh match alongside, on its own thread, and compares
//! the fingerprints). Several missions play side by side, one thread each, and print in
//! order as they finish. Exits non-zero unless every mission played is won.
#![allow(clippy::disallowed_methods)] // wall-clock timing of the run

use canopy_content::{
    Content,
    campaign::CampaignPackage,
    map::{UtcMap, package},
    placement::Owner,
};
use canopy_sim::{
    MatchSetup, Queued, Slot, SlotKind, World,
    autoplay::{Autoplay, Status},
    campaign::CampaignStart,
};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::Instant,
};

const SECOND: u32 = 40;

struct Args {
    data: PathBuf,
    missions: Vec<String>,
    all: bool,
    seed: u32,
    minutes: u32,
    talk: bool,
    verify: bool,
    /// A plan file to play instead of the map's own (trying changes).
    plan: Option<PathBuf>,
}

fn args() -> Result<Args, String> {
    let mut out = Args {
        data: ".".into(),
        missions: Vec::new(),
        all: false,
        seed: 1,
        minutes: 60,
        talk: false,
        verify: false,
        plan: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--data" => out.data = value()?.into(),
            "--seed" => out.seed = value()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--minutes" => out.minutes = value()?.parse().map_err(|e| format!("--minutes: {e}"))?,
            "--all" => out.all = true,
            "--talk" => out.talk = true,
            "--verify" => out.verify = true,
            "--plan" => out.plan = Some(value()?.into()),
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            mission => out.missions.push(mission.to_string()),
        }
    }
    if out.missions.is_empty() && !out.all {
        return Err("name a mission (its map or step id, or a .utcm path), or --all".into());
    }
    Ok(out)
}

/// A mission to play: its map, and the campaign step it is when it is one.
struct Mission {
    label: String,
    path: PathBuf,
    map: UtcMap,
    campaign: Option<(CampaignPackage, usize)>,
}

fn clock(tick: u32) -> String {
    let s = tick / SECOND;
    format!("{:2}:{:02}", s / 60, s % 60)
}

fn find(campaigns: &[CampaignPackage], name: &str) -> Result<Mission, String> {
    let as_path = Path::new(name);
    let by_path = as_path.extension().is_some_and(|e| e == "utcm");
    for c in campaigns {
        for (index, step) in c.campaign.steps.iter().enumerate() {
            let Some(mission) = step.mission() else {
                continue;
            };
            let Some(file) = mission.map_id().and_then(|m| c.mission_map(m)) else {
                continue;
            };
            let matches = if by_path {
                as_path
                    .canonicalize()
                    .ok()
                    .zip(file.path.canonicalize().ok())
                    .is_some_and(|(a, b)| a == b)
            } else {
                mission.map_id() == Some(name) || name == step.id().as_str()
            };
            if matches {
                let map = package::load(&file.path).map_err(|e| e.to_string())?;
                return Ok(Mission {
                    label: format!(
                        "{} ({}, step {} of {})",
                        step.title(),
                        file.id,
                        index + 1,
                        c.id()
                    ),
                    path: file.path.clone(),
                    map,
                    campaign: Some((c.clone(), index)),
                });
            }
        }
    }
    if by_path {
        let map = package::load(as_path).map_err(|e| e.to_string())?;
        return Ok(Mission {
            label: name.to_string(),
            path: as_path.to_path_buf(),
            map,
            campaign: None,
        });
    }
    Err(format!("no mission {name} in the shipped campaigns"))
}

/// The content the mission plays on: the base's, or with its campaign and map layered.
fn content(data: &Path, base: &Arc<Content>, mission: &Mission) -> Result<Arc<Content>, String> {
    let packages =
        canopy_content::kinds::match_packages(data, &mission.path).map_err(|e| e.to_string())?;
    match Content::layered(&packages, canopy_content::assets::Files::Check) {
        Some(loaded) => loaded.map(Arc::new).map_err(|e| e.to_string()),
        None => Ok(base.clone()),
    }
}

struct Played {
    won: bool,
    tick: u32,
    seconds: f64,
}

/// A mission's printed lines: straight out when it plays alone, kept to print in order when
/// missions play side by side.
struct Log {
    live: bool,
    kept: String,
}

impl Log {
    fn line(&mut self, line: impl std::fmt::Display) {
        if self.live {
            println!("{line}");
        } else {
            let _ = writeln!(self.kept, "{line}");
        }
    }
}

/// What the replay of a run's commands hears from the run.
enum Replayed {
    Command(Queued),
    /// The run ended at this tick: play up to it and answer the fingerprint.
    End(u32),
}

/// Replays the commands `heard` in a fresh match as they come, and answers its fingerprint
/// at the tick the run ended.
fn replay(
    content: Arc<Content>,
    map: &UtcMap,
    setup: MatchSetup,
    start: &CampaignStart,
    heard: mpsc::Receiver<Replayed>,
) -> Result<u32, String> {
    let mut again = World::new_campaign(content, map, setup, start).map_err(|e| e.to_string())?;
    for message in heard {
        let tick = match &message {
            Replayed::Command(command) => command.tick,
            Replayed::End(tick) => *tick,
        };
        while again.tick() < tick {
            again.step();
        }
        match message {
            Replayed::Command(command) => {
                let _ = again.enqueue(command);
            }
            Replayed::End(_) => return Ok(again.fingerprint()),
        }
    }
    Err("the run ended without its last tick".into())
}

fn play(
    args: &Args,
    base: &Arc<Content>,
    mission: &Mission,
    log: &mut Log,
) -> Result<Played, String> {
    let plan = match &args.plan {
        Some(file) => {
            std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?
        }
        None => mission
            .map
            .mission
            .as_ref()
            .and_then(|m| m.autoplay.clone())
            .ok_or("the map has no autoplay plan (autoplay.lua)")?,
    };
    let content = content(&args.data, base, mission)?;
    let (race, start) = match &mission.campaign {
        Some((c, index)) => (
            Some(c.campaign.race.clone()),
            CampaignStart {
                difficulty: Default::default(),
                player: 0,
                locked: c.campaign.locked(&content, *index),
                heroes: Vec::new(),
                hero_level_cap: c.campaign.steps[*index]
                    .mission()
                    .and_then(|m| m.hero_level_cap),
                variables: BTreeMap::new(),
            },
        ),
        None => (None, CampaignStart::default()),
    };
    let mut slots = vec![Slot {
        difficulty: Default::default(),
        player: 0,
        kind: SlotKind::Human,
        name: None,
        team: None,
        hero: None,
        race,
    }];
    for start in mission.map.player_starts.iter().filter(|s| s.player > 1) {
        slots.push(Slot {
            difficulty: Default::default(),
            player: start.player - 1,
            kind: SlotKind::Ai,
            name: None,
            team: None,
            hero: None,
            race: None,
        });
    }
    let setup = MatchSetup {
        seed: args.seed,
        slots,
        ..Default::default()
    };
    let map = Arc::new(mission.map.clone());
    let mut world = World::new_campaign(content.clone(), &map, setup.clone(), &start)
        .map_err(|e| e.to_string())?;
    let mut autoplay = Autoplay::new(&plan, map.clone())?;
    std::thread::scope(|threads| {
        let (tell, heard) = mpsc::channel();
        let verify = args.verify.then(|| {
            let (content, map, setup, start) = (content.clone(), &map, setup.clone(), &start);
            threads.spawn(move || replay(content, map, setup, start, heard))
        });
        let played = play_out(
            args,
            &content,
            mission,
            &mut world,
            &mut autoplay,
            &tell,
            log,
        );
        let _ = tell.send(Replayed::End(world.tick()));
        if let Some(verify) = verify {
            let same = verify.join().expect("the replay")? == world.fingerprint();
            log.line(format!(
                "        replay of the commands alone: {}",
                if same { "the same match" } else { "DIFFERS" }
            ));
            if !same {
                return Err("the replay of the run's commands differs".into());
            }
        }
        Ok(played)
    })
}

/// Plays the mission to its end or the time limit, telling the replay every command sent.
fn play_out(
    args: &Args,
    content: &Content,
    mission: &Mission,
    world: &mut World,
    autoplay: &mut Autoplay,
    replay: &mpsc::Sender<Replayed>,
    log: &mut Log,
) -> Played {
    log.line(format!("{} · seed {}", mission.label, args.seed));
    let started = Instant::now();
    let limit = args.minutes * 60 * SECOND;
    let mut sent = 0;
    let mut said = u32::MAX;
    let mut objectives = BTreeMap::new();
    let mut error = None;
    let mut refused = (0u32, String::new(), 0u32);
    while world.tick() < limit && world.state().outcome.is_none() {
        world.step();
        let tick = world.tick();
        for (seq, action) in autoplay.tick(world).into_iter().enumerate() {
            let command = Queued {
                tick,
                player: 0,
                seq: seq as u32,
                action,
            };
            if std::env::var_os("AUTOPLAY_COMMANDS").is_some() {
                log.line(format!("{}  {:?}", clock(tick), command.action));
            }
            if let Err(e) = world.enqueue(command.clone()) {
                log.line(format!("{}  command refused: {e}", clock(tick)));
            }
            // A replay that failed to start says so when it is joined.
            let _ = replay.send(Replayed::Command(command));
            sent += 1;
        }
        for line in autoplay.drain_lines() {
            log.line(line);
        }
        for line in world.take_script_log() {
            let kind = if line.warning { "warning" } else { "log" };
            log.line(format!(
                "{}  script {kind}: {}",
                clock(line.tick),
                line.text
            ));
        }
        let state = world.state();
        if let Ok(watch) = std::env::var("AUTOPLAY_WATCH")
            && state.tick.is_multiple_of(10 * SECOND)
            && let Some(e) = state
                .entities
                .iter()
                .find(|e| e.placement.as_deref() == Some(watch.as_str()))
        {
            let u = e.unit.as_ref();
            log.line(format!(
                "{}  {watch} at {:.1},{:.1} hp {:?} order {:?} route {} settled {:?} contained {:?} statuses {} tunnel {:?}",
                clock(state.tick),
                f64::from(e.position.x) / 1000.0,
                f64::from(e.position.y) / 1000.0,
                e.hp,
                u.and_then(|u| u.order.as_ref()),
                u.map_or(0, |u| u.route.len()),
                u.map(|u| u.settled),
                u.and_then(|u| u.contained),
                e.statuses.len(),
                u.and_then(|u| u.tunnel.as_ref())
            ));
        }
        // Refused commands, each new reason once in a row.
        let after = refused.0;
        for fact in state.facts.iter().filter(|f| {
            f.id > after
                && f.owner == Owner::Player(0)
                && f.kind == canopy_sim::state::FactKind::Error
        }) {
            // Each reason once in a row, or again after ten seconds.
            if fact.message != refused.1 || fact.tick >= refused.2 + 10 * SECOND {
                log.line(format!(
                    "{}  refused: {}",
                    clock(state.tick),
                    content.text.say(&fact.message)
                ));
                refused.2 = fact.tick;
                if std::env::var_os("AUTOPLAY_COMMANDS").is_some() {
                    for e in state.entities.iter().filter(|e| {
                        e.owner == Owner::Player(0)
                            && e.unit.as_ref().is_some_and(|u| u.order.is_none())
                            && e.hp.is_some_and(|h| h > 0)
                    }) {
                        log.line(format!(
                            "          idle {} {:?} at {},{}",
                            e.id.0,
                            e.placement,
                            e.position.x / 1000,
                            e.position.y / 1000
                        ));
                    }
                }
            }
            refused = (fact.id, fact.message.clone(), refused.2);
        }
        if let Some(m) = &state.mission {
            if args.talk
                && let Some(line) = m.dialogue.last().filter(|d| d.id != said)
            {
                said = line.id;
                let say = |s: &str| content.text.say(s);
                log.line(format!(
                    "{}    {}: {}",
                    clock(state.tick),
                    say(&line.speaker),
                    say(&line.text)
                ));
            }
            for (id, objective) in &m.objective_states {
                if objectives.get(id) != Some(objective) {
                    log.line(format!(
                        "{}  objective {id}: {objective:?}",
                        clock(state.tick)
                    ));
                    objectives.insert(id.clone(), *objective);
                }
            }
            if m.error != error {
                error = m.error.clone();
                if let Some(e) = &error {
                    log.line(format!("{}  MISSION SCRIPT ERROR: {e}", clock(state.tick)));
                }
            }
        }
    }
    let seconds = started.elapsed().as_secs_f64();
    let state = world.state();
    let won = state
        .outcome
        .as_ref()
        .is_some_and(|o| o.winner == Some(Owner::Player(0)));
    let army = state
        .entities
        .iter()
        .filter(|e| e.owner == Owner::Player(0) && e.unit.is_some() && e.hp.is_some_and(|h| h > 0))
        .count();
    let outcome = match &state.outcome {
        Some(_) if won => "victory".to_string(),
        Some(o) => format!("defeat ({:?})", o.defeated),
        None => format!("no outcome after {} minutes", args.minutes),
    };
    let plan_state = match autoplay.status() {
        Status::Running => "running".to_string(),
        Status::Finished => "done".to_string(),
        Status::Failed(e) => format!("failed: {e}"),
    };
    log.line(format!(
        "{}  {outcome} · {} units left · plan {plan_state} · {} commands · {seconds:.1} s",
        clock(state.tick),
        army,
        sent,
    ));
    Played {
        won,
        tick: state.tick,
        seconds,
    }
}

fn main() {
    let args = args().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    });
    let base = Arc::new(Content::load(&args.data).unwrap_or_else(|e| panic!("content: {e}")));
    let campaigns =
        canopy_content::campaign::library(&args.data).unwrap_or_else(|e| panic!("campaigns: {e}"));
    let mut names = args.missions.clone();
    if args.all {
        for c in &campaigns {
            for step in &c.campaign.steps {
                if let Some(map) = step.mission().and_then(|m| m.map_id())
                    && c.mission_map(map)
                        .is_some_and(|f| f.path.join(package::AUTOPLAY_SCRIPT).is_file())
                {
                    names.push(map.to_string());
                }
            }
        }
    }
    let live = names.len() == 1;
    let results: Vec<(String, Result<Played, String>)> = std::thread::scope(|threads| {
        let running: Vec<_> = names
            .iter()
            .map(|name| {
                let (args, base, campaigns) = (&args, &base, &campaigns);
                threads.spawn(move || {
                    let mut log = Log {
                        live,
                        kept: String::new(),
                    };
                    let result = find(campaigns, name).and_then(|m| play(args, base, &m, &mut log));
                    if let Err(e) = &result {
                        log.line(format!("{name}: {e}"));
                    }
                    (log.kept, result)
                })
            })
            .collect();
        names
            .iter()
            .zip(running)
            .map(|(name, thread)| {
                let (kept, result) = thread.join().expect("a mission's thread");
                println!("{kept}");
                (name.clone(), result)
            })
            .collect()
    });
    if results.len() > 1 {
        println!("mission              outcome   game time   run");
        for (name, result) in &results {
            match result {
                Ok(p) => println!(
                    "{name:<20} {:<9} {:>9}   {:>5.1} s",
                    if p.won { "victory" } else { "LOST" },
                    clock(p.tick).trim(),
                    p.seconds
                ),
                Err(_) => println!("{name:<20} ERROR"),
            }
        }
    }
    if !results.iter().all(|(_, r)| r.as_ref().is_ok_and(|p| p.won)) {
        std::process::exit(1);
    }
}
