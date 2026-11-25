//! Every shipped campaign passes the package check of `canopy check` (docs/campaign.md
//! "Checking a mission"): the campaign's own rules, and each mission's map rules, text keys
//! and mission check (no stranded unit, no wave region in a building or on closed ground,
//! every region and wave target open to the real pathfinder, no scripted crate walling a
//! corridor, every scene playing skipped without a script error and ending with cinematic
//! mode off). No test here names a shipped map.
//!
//! `cargo test -p canopy-sim --test sim mission_shipped:: -- --nocapture` prints each mission's
//! routes with their narrowest width, and what is flagged.
#![allow(clippy::disallowed_methods)] // wall-clock timing of the check, printed only

use crate::shipped::{self, data};
use canopy_content::{assets::Files, campaign, sources::Sources};
use canopy_sim::package_check;
use std::time::Instant;

#[test]
fn shipped_campaigns_pass_the_package_check() {
    let sources = Sources::new(data());
    let mut problems = Vec::new();
    let mut missions = Vec::new();
    for package in campaign::library(data()).unwrap_or_else(|errors| panic!("{errors}")) {
        let target = sources.target(&package.package.root, shipped::base(), Files::Skip);
        problems.extend(target.problems);
        for (file, loaded) in target.maps {
            match loaded {
                Ok((map, content)) => {
                    missions.push((format!("{}/{}", package.id(), file.id), map, content))
                }
                Err(error) => problems.push(format!("{}: {error}", file.file)),
            }
        }
    }
    // One mission a thread: each check is independent.
    let checked: Vec<(String, package_check::Checked, f64)> = std::thread::scope(|scope| {
        let runs: Vec<_> = missions
            .iter()
            .map(|(name, map, content)| {
                scope.spawn(move || {
                    let started = Instant::now();
                    let checked = package_check::map(content, map, name);
                    (name.clone(), checked, started.elapsed().as_secs_f64())
                })
            })
            .collect();
        runs.into_iter()
            .map(|run| run.join().expect("the check runs"))
            .collect()
    });
    for (name, checked, seconds) in checked {
        let report = checked.mission.unwrap_or_default();
        print!(
            "{name}: {} scenes, {} routes, {} problems ({seconds:.1} s)\n{}",
            report.scenes.len(),
            report.routes.len(),
            checked.problems.len(),
            report.describe()
        );
        problems.extend(checked.problems.into_iter().map(|p| format!("{name}: {p}")));
    }
    assert!(
        problems.is_empty(),
        "The package check found:\n{}",
        problems.join("\n")
    );
}
