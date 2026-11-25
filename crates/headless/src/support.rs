//! What the headless tools share: `--help`, the packages named beside the data folder
//! (`--package`), the names scripts use (players numbered from 1, text keys read as
//! words), the match's end as scripts hear it, and the script error that stops a run.
//! Finding maps and layering their packages is the content library's
//! (`canopy_content::sources`).

use canopy_content::{Content, placement::Owner};
use canopy_sim::World;
use std::collections::BTreeMap;

/// Ticks a second.
pub const SECOND: u32 = 40;

/// Whether `args` ask for help.
pub fn asks_help(args: &[String]) -> bool {
    args.iter().any(|a| a == "--help" || a == "-h")
}

/// Prints `usage` and exits when the process's arguments ask for help (the examples).
pub fn help(usage: &str) {
    if asks_help(&std::env::args().skip(1).collect::<Vec<_>>()) {
        print!("{usage}");
        std::process::exit(0);
    }
}

/// The lines every tool's help shows for the packages it reads.
pub const PACKAGE_OPTIONS: &str = "\
  --data <folder>     the game data: the installed game's, or a repository checkout
  --package <path>    also find maps and missions in this campaign (.utcc), map (.utcm) or
                      folder of maps (the user folder's maps/, say); repeatable
";

/// `m:ss` of a tick.
pub fn clock(tick: u32) -> String {
    let s = tick / SECOND;
    format!("{}:{:02}", s / 60, s % 60)
}

/// An owner as scripts number it: `Player.Get(1)` is player 1.
pub fn player(owner: Owner) -> String {
    match owner {
        Owner::Player(p) => format!("player {}", u32::from(p) + 1),
        Owner::Nobody => "neutral".into(),
    }
}

/// Owners as scripts number them, joined.
pub fn players(owners: &[Owner]) -> String {
    if owners.is_empty() {
        return "none".into();
    }
    owners
        .iter()
        .map(|&o| player(o))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The match's winners as its script hears them in `MatchEnded`: the winner and its
/// allies among the seated players.
pub fn winners(world: &World) -> Vec<Owner> {
    let Some(winner) = world.state().outcome.as_ref().and_then(|o| o.winner) else {
        return Vec::new();
    };
    let mut out: Vec<Owner> = world
        .setup()
        .slots
        .iter()
        .map(|s| Owner::Player(s.player))
        .filter(|&o| {
            o == winner || world.teams().relation(o, winner) == canopy_sim::teams::Relation::Ally
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// A text key or encoded message as players read it; other text as it is.
pub fn say(content: &Content, text: &str) -> String {
    content.text.say(text).to_string()
}

/// The script's error, when it stopped with one.
pub fn script_error(world: &World) -> Option<&str> {
    world.state().mission.as_ref()?.error.as_deref()
}

/// Ends a decided match as the game does: one more tick, in which a script listening for
/// `MatchEnded` hears it and runs its handler. Returns what the script left in each
/// player's persistent store (D203), by player as scripts number them: what the game would
/// keep for a player whose store it loaded.
pub fn end_match(world: &mut World) -> BTreeMap<String, String> {
    if world.state().outcome.is_some() {
        world.step();
    }
    let Some(mission) = &world.state().mission else {
        return BTreeMap::new();
    };
    mission
        .persistent
        .iter()
        .filter(|(_, store)| !store.entries.is_empty())
        .map(|(&p, store)| {
            let entries: Vec<String> = store
                .entries
                .iter()
                .map(|(k, v)| format!("{k} = {v:?}"))
                .collect();
            (player(Owner::Player(p)), entries.join(", "))
        })
        .collect()
}
