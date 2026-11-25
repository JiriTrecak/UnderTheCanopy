//! Watches a map play itself headless: a computer player in every start, on the start's
//! team when the map locks one (D198), with the map's own game data layered over the
//! base. Every `--every` seconds it prints each player's living units, heroes (with
//! experience), buildings and goods, and the script's lines as they are said; at the end
//! the outcome, after the script heard it (`MatchEnded`). Players are numbered as scripts
//! number them. The first script error stops the watch and exits 1; `--json` prints one
//! record of the whole watch instead of text. `MAP_WATCH_PRESS=<node path>` has player 1 press a node of the map's interface
//! every minute (from 0:30) and prints the interface's lists after each press.
//! `MAP_WATCH_CASTS=1` counts every ability released in the match and prints the tally at
//! the end, by ability (to see which spells the heroes actually cast).
//! `MAP_WATCH_SCORE=1` prints a scoreboard at the end: each seat's hero kills and deaths
//! (the map's `kills.p<n>`/`deaths.p<n>`), its bounties (last hits on creeps and camps), its
//! last hits and denies as the match counts them (`State.farm`) and
//! the structures each side still has standing; with `MAP_WATCH_DEATHS=1` also each hero's
//! death as it happens (when, whose, what struck the blow, where, its AI's latest reasons).
//! `MAP_WATCH_REASONS=1` samples every computer seat's latest order reason every five
//! seconds and prints the tally at the end (where its time goes).
//!
//! `--help` lists the options.
#![allow(clippy::disallowed_methods)] // the environment's switches (`MAP_WATCH_*`)

use crate::support::{self, clock, player};
use canopy_content::{Content, assets::Files, placement::Owner, sources::Sources};
use canopy_sim::{MatchSetup, Slot, SlotKind, World};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, process::ExitCode};

const USAGE: &str = "\
canopy watch --map <id|path> [options]   watch a map play itself headless, a computer in every seat

Options:
  --map <id|path>     the map: an id the data or a --package holds, or a .utcm folder
  --minutes <n>       how long to watch (20)
  --every <n>         seconds between reports (60)
  --seed <n>          the match's seed (1)
  --races <a,b,…>     the seats' races in turn
  --seats <n>         computer players in the first n starts only
  --option <k=v>      a map option (`--option heroes=random`); repeatable
  --json              one JSON record of the watch instead of text
";

const EXAMPLE: &str = "
Example:
  canopy watch --map my-map.utcm --minutes 10 --seats 2
";

struct Args {
    sources: Sources,
    /// Whether loading checks the asset files (a repository checkout's data).
    files: Files,
    map: String,
    json: bool,
    minutes: u32,
    every: u32,
    seed: u32,
    races: Vec<String>,
    seats: Option<usize>,
    /// The map's options (`--option heroes=random`).
    options: std::collections::BTreeMap<String, String>,
}

/// The arguments; `None` when they ask for help.
fn args(arguments: Vec<String>, data: PathBuf, files: Files) -> Result<Option<Args>, String> {
    if support::asks_help(&arguments) {
        print!("{USAGE}{}{EXAMPLE}", support::PACKAGE_OPTIONS);
        return Ok(None);
    }
    let mut a = Args {
        sources: Sources::new(data),
        files,
        map: String::new(),
        json: false,
        minutes: 20,
        every: 60,
        seed: 1,
        races: Vec::new(),
        seats: None,
        options: Default::default(),
    };
    let mut it = arguments.into_iter();
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--data" => a.sources.data = value()?.into(),
            "--package" => a.sources.packages.push(value()?.into()),
            "--map" => a.map = value()?,
            "--json" => a.json = true,
            "--minutes" => a.minutes = value()?.parse().map_err(|e| format!("{e}"))?,
            "--every" => a.every = value()?.parse().map_err(|e| format!("{e}"))?,
            "--seed" => a.seed = value()?.parse().map_err(|e| format!("{e}"))?,
            "--races" => a.races = value()?.split(',').map(str::to_string).collect(),
            "--seats" => a.seats = Some(value()?.parse().map_err(|e| format!("{e}"))?),
            "--option" => {
                let v = value()?;
                let (key, choice) = v.split_once('=').ok_or("--option takes key=choice")?;
                a.options.insert(key.into(), choice.into());
            }
            other => return Err(format!("unknown option {other} (see --help)")),
        }
    }
    if a.map.is_empty() {
        return Err("--map <id or path> is required (see --help)".into());
    }
    Ok(Some(a))
}

/// Runs the watch with `arguments` (after the command's name), `--data` defaulting to
/// `data`: 1 when it cannot watch or the script stops with an error.
pub fn run(arguments: Vec<String>, data: PathBuf, files: Files) -> ExitCode {
    match args(arguments, data, files).and_then(|args| args.map_or(Ok(()), |a| watch(&a))) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("watch: {e}");
            ExitCode::FAILURE
        }
    }
}

fn watch(args: &Args) -> Result<(), String> {
    let file = args.sources.map(&args.map)?;
    let map = file.load().map_err(|e| format!("{}: {e}", file.file))?;
    let content = args.sources.content_of(&file.path, args.files)?;
    let slots = map
        .player_starts
        .iter()
        .take(args.seats.unwrap_or(usize::MAX))
        .enumerate()
        .map(|(i, start)| Slot {
            difficulty: Default::default(),
            player: start.player.saturating_sub(1),
            kind: SlotKind::Ai,
            name: None,
            team: start.team.map(|t| t.saturating_sub(1)),
            hero: None,
            race: (!args.races.is_empty()).then(|| args.races[i % args.races.len()].clone()),
        })
        .collect();
    let setup = MatchSetup {
        seed: args.seed,
        slots,
        options: args.options.clone(),
        ..Default::default()
    };
    let mut world = World::new(content.clone(), &map, setup).map_err(|e| e.0)?;
    let mut record =
        json!({"map": file.id, "seed": args.seed, "reports": [], "lines": [], "log": []});
    // MAP_WATCH_PATH=x0,z0,x1,z1 prints the walkable cells in that box (`.` open, `#` not).
    if let Ok(b) = std::env::var("MAP_WATCH_PATH") {
        let v: Vec<i64> = b.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        if let [x0, z0, x1, z1] = v[..] {
            let t = world.terrain();
            for z in z0..=z1 {
                let row: String = (x0..=x1)
                    .map(|x| match t.cell(x, z) {
                        Some(c) if t.walkable(c) => '.',
                        _ => '#',
                    })
                    .collect();
                println!("{z:4} {row}");
            }
            return Ok(());
        }
    }
    let ticks_per_second = 40;
    let end = args.minutes * 60 * ticks_per_second;
    let mut last_line = 0;
    let press = std::env::var("MAP_WATCH_PRESS").ok();
    let tally_casts = std::env::var("MAP_WATCH_CASTS").is_ok();
    let mut casts: BTreeMap<String, u32> = BTreeMap::new();
    let score = std::env::var("MAP_WATCH_SCORE").is_ok();
    let deaths_log = score && std::env::var("MAP_WATCH_DEATHS").is_ok();
    let reasons = std::env::var("MAP_WATCH_REASONS").is_ok();
    let mut reason_tally: BTreeMap<String, u32> = BTreeMap::new();
    let mut bounties: BTreeMap<Owner, u32> = BTreeMap::new();
    let mut next_fact = 0;
    let mut causes: BTreeMap<(Owner, &'static str), u32> = BTreeMap::new();
    let mut next_death = 0;
    while world.tick() < end && world.state().outcome.is_none() {
        if let Some(node) = &press
            && world.tick() % (60 * ticks_per_second) == 30 * ticks_per_second
        {
            let tick = world.tick();
            world
                .enqueue(canopy_sim::Queued {
                    tick,
                    player: 0,
                    seq: 0,
                    action: canopy_sim::action::Action::Interface {
                        node: node.clone(),
                        action: "press".into(),
                        index: None,
                    },
                })
                .map_err(|e| format!("{e:?}"))?;
        }
        world.step();
        if tally_casts {
            for e in world.drain_events() {
                if e.kind == canopy_sim::abilities::EventKind::Released {
                    *casts
                        .entry(world.catalog().spells.name(e.ability).to_string())
                        .or_default() += 1;
                }
            }
        }
        if score {
            for f in world.state().facts.iter().filter(|f| f.id >= next_fact) {
                if f.message == "message.bounty" {
                    *bounties.entry(f.owner).or_default() += 1;
                }
            }
            next_fact = world.state().counters.fact;
            // Heroes' deaths by what struck the blow: a hero (or its summon), a lane creep,
            // a tower (a crew in its lookout), a camp creature, or other.
            let since = next_death;
            for d in world.events().deaths().filter(|d| d.sequence > since) {
                next_death = d.sequence;
                if !world.catalog().get(d.definition).is_hero() {
                    continue;
                }
                let source = d.source.and_then(|s| world.state().entities.get(s));
                let cause = match (source, d.killer) {
                    (Some(e), _)
                        if e.unit
                            .as_ref()
                            .is_some_and(|u| u.contained.is_some() || u.garrison.is_some()) =>
                    {
                        "tower"
                    }
                    (Some(e), _) if e.unit.is_none() => "tower",
                    (Some(e), _) if world.catalog().get(e.definition).is_hero() => "hero",
                    (_, None) | (_, Some(Owner::Nobody)) => "neutral or none",
                    (_, Some(Owner::Player(p))) if p < 6 => "hero side",
                    _ => "lane creep",
                };
                *causes.entry((d.owner, cause)).or_default() += 1;
                if deaths_log {
                    let (x, y) = world
                        .state()
                        .entities
                        .get(d.entity)
                        .map_or((0, 0), |e| e.position.cell());
                    // What the seat's AI last ordered (its latest reasons).
                    let seat = match d.owner {
                        Owner::Player(p) => Some(p),
                        Owner::Nobody => None,
                    };
                    let why: Vec<String> = world
                        .ai_summaries()
                        .into_iter()
                        .filter(|s| Some(s.player) == seat)
                        .flat_map(|s| s.trace.into_iter().rev().take(3))
                        .map(|t| t.reason)
                        .collect();
                    println!(
                        "  death [{}] {} by {cause} at {x},{y}: {}",
                        clock(world.tick()),
                        player(d.owner),
                        why.join(" / ")
                    );
                }
            }
        }
        let tick = world.tick();
        // Every five seconds, what each computer seat last ordered.
        if reasons && tick % (5 * ticks_per_second) == 0 {
            for s in world.ai_summaries() {
                if let Some(t) = s.trace.last() {
                    *reason_tally.entry(t.reason.clone()).or_default() += 1;
                }
            }
        }
        if press.is_some() && tick % (60 * ticks_per_second) == 32 * ticks_per_second {
            let view = world.view(Owner::Player(0));
            for s in view.mission.iter().flat_map(|m| m.ui.iter()) {
                if let canopy_sim::mission::sandbox::Scalar::List(rows) = &s.value {
                    println!("[{}] ui {} ({} rows)", clock(tick), s.path, rows.len());
                    for row in rows {
                        println!("    {row:?}");
                    }
                } else if s.field == canopy_sim::mission::ui::Field::Visible {
                    println!("[{}] ui {} visible {:?}", clock(tick), s.path, s.value);
                }
            }
        }
        script_log(&mut world, &args, &mut record);
        if let Some(d) = world
            .state()
            .mission
            .as_ref()
            .and_then(|m| m.dialogue.last())
            && d.id != last_line
        {
            last_line = d.id;
            let (speaker, text) = (
                support::say(&content, &d.speaker),
                support::say(&content, &d.text),
            );
            if args.json {
                record["lines"]
                    .as_array_mut()
                    .expect("lines")
                    .push(json!({"time": clock(tick), "speaker": speaker, "portrait": d.portrait.as_str(), "text": text}));
            } else {
                println!(
                    "[{}] {speaker} ({}): {text}",
                    clock(tick),
                    d.portrait.as_str()
                );
            }
        }
        if let Some(error) = support::script_error(&world) {
            return stopped(&args, record, tick, error);
        }
        if tick % (args.every * ticks_per_second) == 0 {
            report(&world, &content, &args, &mut record);
        }
    }
    let persistent = support::end_match(&mut world);
    script_log(&mut world, &args, &mut record);
    if let Some(error) = support::script_error(&world) {
        return stopped(&args, record, world.tick(), error);
    }
    report(&world, &content, &args, &mut record);
    if tally_casts {
        println!("casts:");
        for (ability, n) in &casts {
            println!("  {n:5}  {ability}");
        }
    }
    if reasons {
        println!("latest orders, sampled every five seconds:");
        let mut rows: Vec<_> = reason_tally.into_iter().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for (reason, n) in rows {
            println!("  {n:5}  {reason}");
        }
    }
    if score {
        scoreboard(&world, &bounties);
        println!("hero deaths by cause:");
        for ((owner, cause), n) in &causes {
            println!("  {} {cause}: {n}", player(*owner));
        }
    }
    let winners = support::winners(&world);
    let outcome = world.state().outcome.as_ref();
    if args.json {
        record["outcome"] = outcome.map_or(Value::Null, |o| {
            json!({
                "time": clock(world.tick()),
                "winners": winners.iter().map(|&w| player(w)).collect::<Vec<_>>(),
                "defeated": o.defeated.iter().map(|&d| player(d)).collect::<Vec<_>>(),
            })
        });
        record["persistent"] = json!(persistent);
        println!("{record}");
        return Ok(());
    }
    for (seat, store) in &persistent {
        println!("persistent store of {seat}: {store}");
    }
    match outcome {
        Some(o) => println!(
            "outcome at {}: won by {}; defeated {}",
            clock(world.tick()),
            support::players(&winners),
            support::players(&o.defeated)
        ),
        None => println!("no outcome after {}", clock(world.tick())),
    }
    Ok(())
}

/// The script's `Debug.Log` lines and warnings since the last call: printed, or kept in the
/// `--json` record.
fn script_log(world: &mut World, args: &Args, record: &mut Value) {
    for line in world.take_script_log() {
        let kind = if line.warning { "warning" } else { "log" };
        if args.json {
            record["log"]
                .as_array_mut()
                .expect("log")
                .push(json!({"time": clock(line.tick), "kind": kind, "text": line.text}));
        } else {
            println!("[{}] script {kind}: {}", clock(line.tick), line.text);
        }
    }
}

/// The watch stopped at a script error: says so and fails.
fn stopped(args: &Args, mut record: Value, tick: u32, error: &str) -> Result<(), String> {
    if args.json {
        record["error"] = json!({"time": clock(tick), "text": error});
        println!("{record}");
    }
    Err(format!("script error at {}: {error}", clock(tick)))
}

/// Each seat's hero kills, deaths and bounties; each owner's structures standing.
fn scoreboard(world: &World, bounties: &BTreeMap<Owner, u32>) {
    let store = world.state().mission.as_ref().map(|m| &m.store);
    let stored = |key: String| {
        store
            .and_then(|s| s.get(&key))
            .map_or_else(|| "0".to_string(), |v| format!("{v:?}"))
    };
    println!("score:");
    for (owner, n) in bounties {
        if let Owner::Player(p) = owner {
            let farm = world.state().farm.get(owner).copied().unwrap_or_default();
            println!(
                "  {}: kills {} deaths {} bounties {n} last hits {} denies {}",
                player(*owner),
                stored(format!("kills.p{}", p + 1)),
                stored(format!("deaths.p{}", p + 1)),
                farm.last_hits,
                farm.denies,
            );
        }
    }
    let mut standing: BTreeMap<(Owner, String), u32> = BTreeMap::new();
    for e in world.state().entities.iter() {
        if e.unit.is_none() && e.hp.is_some_and(|hp| hp > 0) && e.owner != Owner::Nobody {
            let id = world.catalog().id(e.definition).as_str();
            let kind = id.rsplit('.').next().unwrap_or(id).to_string();
            *standing.entry((e.owner, kind)).or_default() += 1;
        }
    }
    for ((owner, kind), n) in standing {
        println!("  {} {kind}: {n}", player(owner));
    }
}

#[derive(Default)]
struct Tally {
    units: u32,
    buildings: u32,
    heroes: Vec<Value>,
}

/// Each owner's living units, buildings, goods and heroes: printed, or kept in the
/// `--json` record.
fn report(world: &World, content: &Content, args: &Args, record: &mut Value) {
    let state = world.state();
    let catalog = world.catalog();
    let mut by: BTreeMap<Owner, Tally> = BTreeMap::new();
    for e in state.entities.iter() {
        if e.hp.is_none_or(|hp| hp == 0) && !e.fallen {
            continue;
        }
        let t = by.entry(e.owner).or_default();
        let id = catalog.id(e.definition).as_str();
        if let Some(p) = &e.progression {
            let items: Vec<&str> = e
                .equipment
                .as_ref()
                .map(|q| {
                    q.slots
                        .iter()
                        .flatten()
                        .map(|&d| {
                            let id = catalog.id(d).as_str();
                            id.rsplit('.').next().unwrap_or(id)
                        })
                        .collect()
                })
                .unwrap_or_default();
            t.heroes.push(json!({
                "hero": id,
                "name": support::say(content, &format!("{id}.name")),
                "fallen": e.fallen,
                "experience": p.experience,
                "ranks": e.caster.as_ref().map(|c| c.ranks.clone()).unwrap_or_default(),
                "at": [
                    (f64::from(e.position.x) / f64::from(canopy_sim::entity::Milli::CELL)).round(),
                    (f64::from(e.position.y) / f64::from(canopy_sim::entity::Milli::CELL)).round(),
                ],
                "items": items,
            }));
        } else if e.unit.is_some() {
            t.units += 1;
        } else if e.construction.is_some() || e.production.is_some() || e.shop.is_some() {
            t.buildings += 1;
        }
    }
    if !args.json {
        println!("— {} —", clock(state.tick));
    }
    if let Some(m) = &state.mission {
        let flags: Vec<&str> = m
            .store
            .keys()
            .filter(|k| k.starts_with("elite.") || k.starts_with("mega."))
            .map(String::as_str)
            .collect();
        if !flags.is_empty() && !args.json {
            println!("  script: {}", flags.join(", "));
        }
    }
    if std::env::var_os("MAP_WATCH_AI").is_some() {
        for s in world.ai_summaries() {
            println!(
                "  ai {}: {} {:?}",
                s.player + 1,
                s.operation,
                s.trace.last()
            );
        }
        let mut cells: BTreeMap<(Owner, i32, i32), u32> = BTreeMap::new();
        for e in world.state().entities.iter() {
            if e.unit.is_some()
                && e.progression.is_none()
                && e.hp.is_some_and(|h| h > 0)
                && matches!(e.owner, Owner::Player(p) if p >= 6)
            {
                let c = canopy_sim::entity::Milli::CELL;
                *cells
                    .entry((
                        e.owner,
                        e.position.x / c / 32 * 32,
                        e.position.y / c / 32 * 32,
                    ))
                    .or_default() += 1;
            }
        }
        for ((o, x, y), n) in cells {
            println!("    {} {n} near {x},{y}", player(o));
        }
        for e in world.state().entities.iter() {
            if e.unit.is_some() && matches!(e.owner, Owner::Player(p) if p < 6) {
                println!(
                    "    {} {} at {:.1},{:.1} order {:?}",
                    player(e.owner),
                    world.catalog().id(e.definition).as_str(),
                    f64::from(e.position.x) / f64::from(canopy_sim::entity::Milli::CELL),
                    f64::from(e.position.y) / f64::from(canopy_sim::entity::Milli::CELL),
                    e.unit.as_ref().map(|u| format!("{:?}", u.order)
                        .chars()
                        .take(120)
                        .collect::<String>())
                );
            }
        }
    }
    let mut seats = Vec::new();
    for (owner, t) in by {
        let goods: BTreeMap<String, Value> = state
            .wallets
            .get(&owner)
            .map(|w| {
                w.iter()
                    .map(|(k, v)| {
                        let id = k.as_str();
                        (id.rsplit('.').next().unwrap_or(id).to_string(), json!(v))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let farm = state
            .farm
            .get(&owner)
            .filter(|f| f.last_hits + f.denies > 0);
        if args.json {
            seats.push(json!({
                "player": player(owner),
                "units": t.units,
                "buildings": t.buildings,
                "goods": goods,
                "lastHits": farm.map_or(0, |f| f.last_hits),
                "denies": farm.map_or(0, |f| f.denies),
                "heroes": t.heroes,
            }));
            continue;
        }
        let goods: Vec<String> = goods.iter().map(|(k, v)| format!("{k} {v}")).collect();
        let heroes: Vec<String> = t
            .heroes
            .iter()
            .map(|h| {
                let items: Vec<&str> = h["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                format!(
                    "{}{} xp {} ranks {} at {},{} [{}]",
                    h["name"].as_str().unwrap_or_default(),
                    if h["fallen"] == json!(true) {
                        " (fallen)"
                    } else {
                        ""
                    },
                    h["experience"],
                    h["ranks"],
                    h["at"][0],
                    h["at"][1],
                    items.join(", "),
                )
            })
            .collect();
        println!(
            "  {}: {} units, {} buildings{}{}{}",
            player(owner),
            t.units,
            t.buildings,
            if goods.is_empty() {
                String::new()
            } else {
                format!(", {}", goods.join(", "))
            },
            farm.map_or(String::new(), |f| {
                format!(", last hits {} denies {}", f.last_hits, f.denies)
            }),
            if heroes.is_empty() {
                String::new()
            } else {
                format!("\n      heroes: {}", heroes.join("; "))
            }
        );
    }
    if args.json {
        record["reports"]
            .as_array_mut()
            .expect("reports")
            .push(json!({"time": clock(state.tick), "seats": seats}));
    }
}
