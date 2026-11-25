//! `canopy check <package>` (docs/scripting.md "Checking"): a campaign or map package loaded
//! as a match loads it and checked without playing it, for anyone making one. The checks
//! are the libraries' ([`canopy_content::sources::Sources::target`],
//! [`canopy_sim::package_check`]); this prints what they find and exits non-zero on a
//! problem.

use crate::paths::Paths;
use anyhow::{Result, bail};
use canopy_content::{assets::Files, sources::Sources};
use std::{path::PathBuf, sync::Arc};

pub const HELP: &str = "\
canopy check <package> [--routes] [--data <folder>]

Loads a campaign (.utcc) or map (.utcm) package as the game would (the base, the campaign,
the map) and checks it: the content's rules, the map's rules, that a match starts and its
script compiles, room at every start, the mission check (units that cannot walk away,
regions on closed ground, routes, every scene's dry run) and the text keys the objectives
and the script name. Prints each problem and exits 1 when there is one.

<package> is a package's folder, or the id of a map or campaign the game finds (the base
game's, or the user folder's maps/ and downloads/).

  --routes         also print each mission's routes and their narrowest width
  --data <folder>  the game data to check against (the installed game's by default)

Example:
  canopy check my-map.utcm
  canopy check my-campaign.utcc --routes
";

struct Args {
    data: Option<PathBuf>,
    package: String,
    routes: bool,
}

fn args(mut it: impl Iterator<Item = String>) -> Result<Option<Args>> {
    let mut out = Args {
        data: None,
        package: String::new(),
        routes: false,
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--data" => {
                out.data = Some(
                    it.next()
                        .ok_or_else(|| anyhow::anyhow!("--data needs a folder"))?
                        .into(),
                )
            }
            "--routes" => out.routes = true,
            other if other.starts_with("--") => bail!("unknown option {other}\n\n{HELP}"),
            package if out.package.is_empty() => out.package = package.to_string(),
            extra => bail!("one package at a time ({extra})\n\n{HELP}"),
        }
    }
    if out.package.is_empty() {
        bail!("name a package to check\n\n{HELP}");
    }
    Ok(Some(out))
}

/// Runs `canopy check` with the arguments after `check`.
pub fn run(arguments: impl Iterator<Item = String>) -> Result<()> {
    let Some(args) = args(arguments)? else {
        print!("{HELP}");
        return Ok(());
    };
    let paths = Paths::resolve(args.data)?;
    let path = package_path(&paths, &args.package)?;
    let files = if crate::data::is_packaged(&paths.data) {
        Files::Skip
    } else {
        Files::Check
    };
    let sources = Sources::new(&paths.data);
    let base = Arc::new(sources.base_content(files).map_err(anyhow::Error::msg)?);
    let target = sources.target(&path, &base, files);
    println!("checking {}", target.label);
    let mut problems = target.problems.len();
    for problem in &target.problems {
        println!("  {problem}");
    }
    for (file, loaded) in &target.maps {
        let (map, content) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                problems += 1;
                println!(
                    "{}: does not load\n  {}",
                    file.id,
                    error.replace('\n', "\n  ")
                );
                continue;
            }
        };
        let checked = canopy_sim::package_check::map(content, map, &file.id);
        problems += checked.problems.len();
        let verdict = match checked.problems.len() {
            0 => "ok".to_string(),
            1 => "1 problem".to_string(),
            n => format!("{n} problems"),
        };
        println!("{}: {verdict}", file.id);
        for problem in &checked.problems {
            println!("  {problem}");
        }
        for warning in &checked.warnings {
            println!("  warning: {warning}");
        }
        if args.routes
            && let Some(report) = &checked.mission
        {
            print!("{}", report.describe());
        }
    }
    if problems > 0 {
        println!("{problems} problem(s)");
        std::process::exit(1);
    }
    println!("no problems");
    Ok(())
}

/// The package `name` names: a folder, or the id of a map or campaign the game finds.
fn package_path(paths: &Paths, name: &str) -> Result<PathBuf> {
    let path = PathBuf::from(name);
    if path.is_dir() {
        return Ok(path);
    }
    if let Some(map) = crate::data::map_files(paths)?
        .into_iter()
        .find(|m| m.id == name)
    {
        return Ok(map.path);
    }
    if let Some(campaign) = canopy_content::campaign::library(&paths.data)
        .map_err(|e| anyhow::anyhow!("campaigns: {e}"))?
        .into_iter()
        .find(|c| c.id() == name)
    {
        return Ok(campaign.package.root);
    }
    bail!("no package {name}: name a .utcc or .utcm folder, or a map or campaign id")
}
