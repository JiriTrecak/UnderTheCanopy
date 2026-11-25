//! Plays a mission headless with its autoplay plan (`autoplay.lua`, docs/campaign.md
//! "Autoplay") steering player 1, as its campaign starts it (the tech up to the mission,
//! the hero level cap), and prints the plan's lines, the objectives, the time and the
//! outcome. Scenes play out in full (the plan waits through them). `--campaign` plays a
//! campaign's missions in order, carrying heroes and variables on as the game does.
//! Several missions play side by side, one thread each, and print in order as they
//! finish. Exits non-zero unless every mission played is won.
#![allow(clippy::disallowed_methods)] // wall-clock timing of the run

use crate::support::{self, SECOND};

use canopy_content::{
    Content,
    assets::Files,
    campaign::{CampaignPackage, Origin},
    kinds::campaign_of,
    map::{UtcMap, package},
    placement::Owner,
    sources::Sources,
};
use canopy_sim::{
    MatchSetup, Queued, Slot, SlotKind, World,
    autoplay::{Autoplay, Status},
    campaign::{CampaignStart, CarriedHero, Progress},
    mission::state::Variable,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, mpsc},
    time::Instant,
};

const USAGE: &str = "\
canopy autoplay <mission>… [options]   play missions headless with their autoplay plans
canopy autoplay --all [options]        every mission of the campaigns found that has a plan
canopy autoplay --campaign <id|path>   a campaign's missions in order, heroes and variables carried

<mission> is a mission map's id or step id in a campaign found, or a .utcm path (a path
inside a campaign's missions/ plays as that campaign's step).

Options:
  --seed <n>          the match's seed (1)
  --minutes <n>       the time limit (60)
  --talk              print the mission's lines too
  --plan <file>       play another plan on the map, to try changes
  --verify            replay the run's commands in a fresh match and compare fingerprints
  --json              one JSON object a mission instead of text
  --help              this
";

const USAGE_PACKAGES: &str = "
Examples:
  canopy autoplay --package my-campaign.utcc first-mission --talk
  canopy autoplay --campaign my-campaign.utcc --verify
";

struct Args {
    sources: Sources,
    /// Whether loading checks the asset files (a repository checkout's data).
    files: Files,
    missions: Vec<String>,
    all: bool,
    campaign: Option<String>,
    seed: u32,
    minutes: u32,
    talk: bool,
    verify: bool,
    json: bool,
    /// A plan file to play instead of the map's own (trying changes).
    plan: Option<PathBuf>,
}

/// The arguments; `None` when they ask for help.
fn args(arguments: Vec<String>, sources: Sources, files: Files) -> Result<Option<Args>, String> {
    if support::asks_help(&arguments) {
        print!("{USAGE}{}{USAGE_PACKAGES}", support::PACKAGE_OPTIONS);
        return Ok(None);
    }
    let mut out = Args {
        sources,
        files,
        missions: Vec::new(),
        all: false,
        campaign: None,
        seed: 1,
        minutes: 60,
        talk: false,
        verify: false,
        json: false,
        plan: None,
    };
    let mut it = arguments.into_iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--data" => out.sources.data = value()?.into(),
            "--package" => out.sources.packages.push(value()?.into()),
            "--campaign" => out.campaign = Some(value()?),
            "--seed" => out.seed = value()?.parse().map_err(|e| format!("--seed: {e}"))?,
            "--minutes" => out.minutes = value()?.parse().map_err(|e| format!("--minutes: {e}"))?,
            "--all" => out.all = true,
            "--talk" => out.talk = true,
            "--verify" => out.verify = true,
            "--json" => out.json = true,
            "--plan" => out.plan = Some(value()?.into()),
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other} (see --help)"));
            }
            mission => out.missions.push(mission.to_string()),
        }
    }
    if out.missions.is_empty() && !out.all && out.campaign.is_none() {
        return Err(
            "name a mission (its map or step id, or a .utcm path), --all or --campaign (see --help)"
                .into(),
        );
    }
    Ok(Some(out))
}

/// A mission to play: its map, and the campaign step it is when it is one.
struct Mission {
    /// What the run is called: the map id.
    name: String,
    path: PathBuf,
    map: UtcMap,
    campaign: Option<(CampaignPackage, usize)>,
}

impl Mission {
    /// The mission as the log heads it: its title, map and step.
    fn label(&self, content: &Content) -> String {
        match &self.campaign {
            Some((c, index)) => format!(
                "{} ({}, step {} of {})",
                support::say(content, c.campaign.steps[*index].title()),
                self.name,
                index + 1,
                c.id()
            ),
            None => self.path.display().to_string(),
        }
    }
}

/// Autoplay's clock: minutes padded to two places.
fn clock(tick: u32) -> String {
    let s = tick / SECOND;
    format!("{:2}:{:02}", s / 60, s % 60)
}

/// The mission at step `index` of `c`.
fn step_mission(c: &CampaignPackage, index: usize) -> Result<Mission, String> {
    let step = &c.campaign.steps[index];
    let file = step
        .mission()
        .and_then(|m| m.map_id())
        .and_then(|m| c.mission_map(m))
        .ok_or_else(|| format!("step {} of {} has no mission map", step.id(), c.id()))?;
    Ok(Mission {
        name: file.id.clone(),
        path: file.path.clone(),
        map: package::load(&file.path).map_err(|e| e.to_string())?,
        campaign: Some((c.clone(), index)),
    })
}

fn same_folder(a: &Path, b: &Path) -> bool {
    a.canonicalize()
        .ok()
        .zip(b.canonicalize().ok())
        .is_some_and(|(a, b)| a == b)
}

/// The mission `name`: a step of the campaigns found (by map or step id, or by its map's
/// path), a mission of the campaign a `.utcm` path lies in, or a map alone.
fn find(campaigns: &[CampaignPackage], name: &str) -> Result<Mission, String> {
    let as_path = Path::new(name);
    let by_path = as_path.extension().is_some_and(|e| e == "utcm");
    let mut outside = Vec::new();
    if by_path && let Some(dir) = campaign_of(as_path) {
        outside
            .push(canopy_content::campaign::open(dir, Origin::Player).map_err(|e| e.to_string())?);
    }
    for c in campaigns.iter().chain(&outside) {
        for (index, step) in c.campaign.steps.iter().enumerate() {
            let Some(file) = step
                .mission()
                .and_then(|m| m.map_id())
                .and_then(|m| c.mission_map(m))
            else {
                continue;
            };
            let matches = if by_path {
                same_folder(as_path, &file.path)
            } else {
                file.id == name || name == step.id().as_str()
            };
            if matches {
                return step_mission(c, index);
            }
        }
    }
    if by_path {
        let map = package::load(as_path).map_err(|e| e.to_string())?;
        return Ok(Mission {
            name: name.to_string(),
            path: as_path.to_path_buf(),
            map,
            campaign: None,
        });
    }
    Err(format!(
        "no mission {name} in the campaigns found (name a campaign with --package)"
    ))
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq)]
enum Ending {
    Victory,
    Defeat(Vec<Owner>),
    /// The time limit passed.
    Undecided,
    /// The mission script stopped with an error.
    ScriptError(String),
    /// The autoplay plan stopped with an error.
    PlanFailed(String),
}

impl Ending {
    fn text(&self, minutes: u32) -> String {
        match self {
            Self::Victory => "victory".into(),
            Self::Defeat(defeated) => format!("defeat ({} defeated)", support::players(defeated)),
            Self::Undecided => format!("no outcome after {minutes} minutes"),
            Self::ScriptError(e) => format!("stopped by a mission script error: {e}"),
            Self::PlanFailed(e) => format!("stopped: the plan failed: {e}"),
        }
    }

    fn key(&self) -> &'static str {
        match self {
            Self::Victory => "victory",
            Self::Defeat(_) => "defeat",
            Self::Undecided => "undecided",
            Self::ScriptError(_) => "scriptError",
            Self::PlanFailed(_) => "planFailed",
        }
    }
}

/// What a mission's run came to.
struct Played {
    ending: Ending,
    tick: u32,
    seconds: f64,
    objectives: BTreeMap<String, Value>,
    /// The heroes and campaign variables a won mission carries on.
    heroes: Vec<CarriedHero>,
    variables: BTreeMap<String, Variable>,
    /// Each player's persistent store after the match's end (D203).
    persistent: BTreeMap<String, String>,
    /// The carried heroes' names, by definition.
    hero_names: BTreeMap<String, String>,
}

impl Played {
    fn won(&self) -> bool {
        self.ending == Ending::Victory
    }
}

/// A mission's printed lines: straight out when it plays alone, kept to print in order
/// when missions play side by side; with `--json`, kept as the events of its record.
struct Log {
    live: bool,
    json: bool,
    kept: String,
    events: Vec<Value>,
}

impl Log {
    fn new(live: bool, json: bool) -> Self {
        Self {
            live,
            json,
            kept: String::new(),
            events: Vec::new(),
        }
    }

    /// A line of the text log only.
    fn line(&mut self, line: impl std::fmt::Display) {
        if self.json {
            return;
        }
        if self.live {
            println!("{line}");
        } else {
            let _ = writeln!(self.kept, "{line}");
        }
    }

    /// Something that happened at `tick`: a line of the text, an event of the record.
    fn at(&mut self, tick: u32, kind: &str, text: impl std::fmt::Display) {
        if self.json {
            self.events.push(
                json!({"time": support::clock(tick), "kind": kind, "text": text.to_string()}),
            );
        } else {
            self.line(format!("{}  {text}", clock(tick)));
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

/// Player 1 as the campaign seats it, and a computer player in every other start.
fn setup(mission: &Mission, seed: u32) -> MatchSetup {
    let race = mission
        .campaign
        .as_ref()
        .map(|(c, _)| c.campaign.race.clone());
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
    MatchSetup {
        seed,
        slots,
        ..Default::default()
    }
}

/// Plays `mission` from `progress` (what its campaign carried so far).
fn play(
    args: &Args,
    base: &Arc<Content>,
    mission: &Mission,
    progress: &Progress,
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
    let content = args.sources.content_for(&mission.path, base, args.files)?;
    let start = match &mission.campaign {
        Some((c, index)) => progress.start(&c.campaign, &content, *index),
        None => CampaignStart::default(),
    };
    let setup = setup(mission, args.seed);
    let map = Arc::new(mission.map.clone());
    let mut world = World::new_campaign(content.clone(), &map, setup.clone(), &start)
        .map_err(|e| e.to_string())?;
    let mut autoplay = Autoplay::new(&plan, map.clone())?;
    log.line(format!("{} · seed {}", mission.label(&content), args.seed));
    std::thread::scope(|threads| {
        let (tell, heard) = mpsc::channel();
        let verify = args.verify.then(|| {
            let (content, map, setup, start) = (content.clone(), &map, setup.clone(), &start);
            threads.spawn(move || replay(content, map, setup, start, heard))
        });
        let mut played = play_out(args, &content, &mut world, &mut autoplay, &tell, log);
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
        if played.won() {
            played.heroes = world.carried_heroes(0);
            played.hero_names = played
                .heroes
                .iter()
                .map(|h| {
                    let id = h.definition.to_string();
                    let name = support::say(&content, &format!("{id}.name"));
                    (id, name)
                })
                .collect();
            played.variables = world
                .state()
                .campaign
                .as_ref()
                .map(|c| c.variables.clone())
                .unwrap_or_default();
        }
        Ok(played)
    })
}

/// Plays the mission to its end, the time limit or the first script error, telling the
/// replay every command sent; a decided match plays one more tick, for `MatchEnded`.
fn play_out(
    args: &Args,
    content: &Content,
    world: &mut World,
    autoplay: &mut Autoplay,
    replay: &mpsc::Sender<Replayed>,
    log: &mut Log,
) -> Played {
    let started = Instant::now();
    let limit = args.minutes * 60 * SECOND;
    let mut sent = 0;
    let mut said = u32::MAX;
    let mut objectives = BTreeMap::new();
    let mut refused = (0u32, String::new(), 0u32);
    let mut stopped = None;
    while world.tick() < limit && world.state().outcome.is_none() && stopped.is_none() {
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
                log.at(tick, "command", format!("{:?}", command.action));
            }
            if let Err(e) = world.enqueue(command.clone()) {
                log.at(tick, "refused", format!("command refused: {e}"));
            }
            // A replay that failed to start says so when it is joined.
            let _ = replay.send(Replayed::Command(command));
            sent += 1;
        }
        for line in autoplay.drain_lines() {
            if log.json {
                log.events
                    .push(json!({"kind": "plan", "text": line.trim()}));
            } else {
                log.line(line);
            }
        }
        if let Status::Failed(e) = autoplay.status() {
            stopped = Some(Ending::PlanFailed(e.clone()));
        }
        for line in world.take_script_log() {
            let kind = if line.warning { "warning" } else { "log" };
            log.at(line.tick, kind, format!("script {kind}: {}", line.text));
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
        // Refused commands, each new reason once in a row, or again after ten seconds.
        let after = refused.0;
        for fact in state.facts.iter().filter(|f| {
            f.id > after
                && f.owner == Owner::Player(0)
                && f.kind == canopy_sim::state::FactKind::Error
        }) {
            if fact.message != refused.1 || fact.tick >= refused.2 + 10 * SECOND {
                log.at(
                    state.tick,
                    "refused",
                    format!("refused: {}", support::say(content, &fact.message)),
                );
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
                log.at(
                    state.tick,
                    "line",
                    format!(
                        "  {}: {}",
                        support::say(content, &line.speaker),
                        support::say(content, &line.text)
                    ),
                );
            }
            for (id, objective) in &m.objective_states {
                if objectives.get(id) != Some(objective) {
                    log.at(
                        state.tick,
                        "objective",
                        format!("objective {id}: {objective:?}"),
                    );
                    objectives.insert(id.clone(), *objective);
                }
            }
        }
        if let Some(e) = support::script_error(world) {
            log.at(
                world.tick(),
                "scriptError",
                format!("MISSION SCRIPT ERROR: {e}"),
            );
            stopped = Some(Ending::ScriptError(e.to_string()));
        }
    }
    let persistent = support::end_match(world);
    for line in world.take_script_log() {
        let kind = if line.warning { "warning" } else { "log" };
        log.at(line.tick, kind, format!("script {kind}: {}", line.text));
    }
    if stopped.is_none()
        && let Some(e) = support::script_error(world)
    {
        log.at(
            world.tick(),
            "scriptError",
            format!("MISSION SCRIPT ERROR in MatchEnded: {e}"),
        );
        stopped = Some(Ending::ScriptError(e.to_string()));
    }
    for (player, store) in &persistent {
        log.at(
            world.tick(),
            "persistent",
            format!("persistent store of {player}: {store}"),
        );
    }
    let seconds = started.elapsed().as_secs_f64();
    let state = world.state();
    let ending = stopped.unwrap_or_else(|| match &state.outcome {
        Some(o) if o.winner == Some(Owner::Player(0)) => Ending::Victory,
        Some(o) => Ending::Defeat(o.defeated.clone()),
        None => Ending::Undecided,
    });
    let army = state
        .entities
        .iter()
        .filter(|e| e.owner == Owner::Player(0) && e.unit.is_some() && e.hp.is_some_and(|h| h > 0))
        .count();
    let plan_state = match autoplay.status() {
        Status::Running => "running".to_string(),
        Status::Finished => "done".to_string(),
        Status::Failed(e) => format!("failed: {e}"),
    };
    log.line(format!(
        "{}  {} · {army} units left · plan {plan_state} · {sent} commands · {seconds:.1} s",
        clock(state.tick),
        ending.text(args.minutes),
    ));
    Played {
        ending,
        tick: state.tick,
        seconds,
        objectives: objectives
            .into_iter()
            .map(|(id, o)| (id, json!(o)))
            .collect(),
        heroes: Vec::new(),
        variables: BTreeMap::new(),
        persistent,
        hero_names: BTreeMap::new(),
    }
}

/// A run's record (`--json`).
fn record(name: &str, args: &Args, played: &Result<Played, String>, log: Log) -> Value {
    let mut out = json!({"mission": name, "seed": args.seed, "events": log.events});
    match played {
        Ok(p) => {
            out["outcome"] = json!(p.ending.key());
            out["time"] = json!(support::clock(p.tick));
            out["tick"] = json!(p.tick);
            out["seconds"] = json!(p.seconds);
            out["objectives"] = json!(p.objectives);
            if !p.persistent.is_empty() {
                out["persistent"] = json!(p.persistent);
            }
            match &p.ending {
                Ending::Defeat(d) => {
                    out["defeated"] =
                        json!(d.iter().map(|&o| support::player(o)).collect::<Vec<_>>());
                }
                Ending::ScriptError(e) | Ending::PlanFailed(e) => out["error"] = json!(e),
                _ => {}
            }
        }
        Err(e) => {
            out["outcome"] = json!("error");
            out["error"] = json!(e);
        }
    }
    out
}

/// What a won mission carried on, as the progress keeps it: one line each.
fn carried(progress: &Progress, names: &BTreeMap<String, String>) -> Vec<String> {
    let mut lines: Vec<String> = progress
        .heroes
        .values()
        .map(|h| {
            let id = h.definition.to_string();
            let name = names.get(&id).unwrap_or(&id);
            format!(
                "hero {name} ({}): {} experience, {} abilities learned, {} items",
                h.definition,
                h.experience,
                h.learned.len(),
                h.items.iter().flatten().count()
            )
        })
        .collect();
    lines.extend(
        progress
            .variables
            .iter()
            .map(|(name, value)| format!("variable {name} = {value}")),
    );
    lines
}

/// `--campaign`: every mission of the campaign in order, from a fresh progress, each
/// starting with what the earlier ones carried on; stops at the first mission not won.
fn play_campaign(
    args: &Args,
    base: &Arc<Content>,
    campaigns: &[CampaignPackage],
    name: &str,
) -> Result<bool, String> {
    let found = match campaigns.iter().find(|c| c.id() == name) {
        Some(c) => c.clone(),
        None if Path::new(name).is_dir() => {
            canopy_content::campaign::open(Path::new(name), Origin::Player)
                .map_err(|e| e.to_string())?
        }
        None => {
            return Err(format!(
                "no campaign {name} (name its id or its .utcc folder)"
            ));
        }
    };
    // Drafts never play (D110).
    let mut c = found;
    c.campaign = c.campaign.playable();
    let mut progress = Progress::default();
    for index in 0..c.campaign.steps.len() {
        let step = &c.campaign.steps[index];
        if step.mission().is_none() {
            progress.finish(&c.campaign, index);
            continue;
        }
        let mission = step_mission(&c, index)?;
        let mut log = Log::new(true, args.json);
        let played = play(args, base, &mission, &progress, &mut log);
        let won = played.as_ref().is_ok_and(Played::won);
        let mut carried_on = Vec::new();
        if let Ok(p) = &played
            && won
        {
            progress.won(&c.campaign, index, p.heroes.clone(), &p.variables);
            carried_on = carried(&progress, &p.hero_names);
        }
        if args.json {
            let mut out = record(&mission.name, args, &played, log);
            out["step"] = json!(index + 1);
            out["campaign"] = json!(c.id());
            out["carried"] = json!(carried_on);
            println!("{out}");
        } else {
            if let Err(e) = &played {
                println!("{}: {e}", mission.name);
            }
            if won {
                println!("        carried on:");
                for line in &carried_on {
                    println!("          {line}");
                }
                if carried_on.is_empty() {
                    println!("          nothing");
                }
            }
            println!();
        }
        if !won {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Runs autoplay with `arguments` (after the command's name) on `sources` (`--data` and
/// `--package` add to them): 0 when every mission played is won, 1 when one is not, 2 when
/// it cannot play.
pub fn run(arguments: Vec<String>, sources: Sources, files: Files) -> ExitCode {
    let fail = |e: String| {
        eprintln!("autoplay: {e}");
        ExitCode::from(2)
    };
    let args = match args(arguments, sources, files) {
        Ok(Some(args)) => args,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => return fail(e),
    };
    let base = match args.sources.base_content(args.files) {
        Ok(base) => Arc::new(base),
        Err(e) => return fail(e),
    };
    let campaigns = match args.sources.campaigns() {
        Ok(installed) => {
            for note in &installed.notes {
                eprintln!("autoplay: note: {note}");
            }
            installed.campaigns
        }
        Err(e) => return fail(format!("campaigns: {e}")),
    };
    if let Some(name) = &args.campaign {
        return match play_campaign(&args, &base, &campaigns, name) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => fail(e),
        };
    }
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
                    let mut log = Log::new(live, args.json);
                    let result = find(campaigns, name)
                        .and_then(|m| play(args, base, &m, &Progress::default(), &mut log));
                    if let Err(e) = &result {
                        log.line(format!("{name}: {e}"));
                    }
                    let kept = std::mem::take(&mut log.kept);
                    let record = args.json.then(|| record(name, args, &result, log));
                    (kept, record, result)
                })
            })
            .collect();
        names
            .iter()
            .zip(running)
            .map(|(name, thread)| {
                let (kept, record, result) = thread.join().expect("a mission's thread");
                match record {
                    Some(record) => println!("{record}"),
                    None => println!("{kept}"),
                }
                (name.clone(), result)
            })
            .collect()
    });
    if results.len() > 1 && !args.json {
        println!("mission              outcome   game time   run");
        for (name, result) in &results {
            match result {
                Ok(p) => println!(
                    "{name:<20} {:<9} {:>9}   {:>5.1} s",
                    if p.won() { "victory" } else { "LOST" },
                    clock(p.tick).trim(),
                    p.seconds
                ),
                Err(_) => println!("{name:<20} ERROR"),
            }
        }
    }
    if results
        .iter()
        .all(|(_, r)| r.as_ref().is_ok_and(Played::won))
    {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
