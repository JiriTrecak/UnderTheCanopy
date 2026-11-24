//! Every shipped map that plays its computer seats itself (`mission.computers: script`)
//! plays them: three minutes with a computer in every start pass without a script error,
//! within the script's limits, and its computer heroes leave where they began and land last
//! hits. No test here names a shipped map.

use canopy_content::{
    Content,
    assets::Files,
    map::{self, Computers},
    placement::Owner,
};
use canopy_sim::{MatchSetup, Slot, SlotKind, World};
use std::{path::Path, sync::Arc};

fn data() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

const MINUTES: u32 = 3;

#[test]
fn maps_that_play_their_computer_seats_play_them() {
    let mut played = 0;
    for file in map::library(data()).unwrap_or_else(|e| panic!("{e}")) {
        let map = file.load().unwrap_or_else(|e| panic!("{}: {e}", file.file));
        let scripted = map
            .mission
            .as_ref()
            .is_some_and(|m| m.computers == Some(Computers::Script));
        if !scripted {
            continue;
        }
        let packages = canopy_content::kinds::match_packages(data(), &file.path)
            .unwrap_or_else(|e| panic!("{}: {e}", file.file));
        let content = Content::from_packages(&packages, Files::Skip)
            .unwrap_or_else(|e| panic!("{}: {e}", file.file));
        let slots = map
            .player_starts
            .iter()
            .map(|start| Slot {
                difficulty: Default::default(),
                player: start.player.saturating_sub(1),
                kind: SlotKind::Ai,
                name: None,
                team: start.team.map(|t| t.saturating_sub(1)),
                hero: None,
                race: None,
            })
            .collect::<Vec<_>>();
        let seats: Vec<Owner> = slots.iter().map(|s| Owner::Player(s.player)).collect();
        let setup = MatchSetup {
            seed: 1,
            slots,
            ..Default::default()
        };
        let mut world = World::new(Arc::new(content), &map, setup)
            .unwrap_or_else(|e| panic!("{}: {}", file.file, e.0));
        let heroes = |world: &World| -> Vec<(u32, (i32, i32))> {
            world
                .state()
                .entities
                .iter()
                .filter(|e| e.progression.is_some() && seats.contains(&e.owner))
                .map(|e| (e.id.0, e.position.cell()))
                .collect()
        };
        // The heroes come after the pick; then they set out from their fountain.
        for _ in 0..40 * 5 {
            world.step();
        }
        let start = heroes(&world);
        assert!(!start.is_empty(), "{}: no computer hero", file.file);
        // Each hero is seen away from where it stood at least once.
        let mut away: Vec<u32> = Vec::new();
        for tick in 0..40 * 60 * MINUTES {
            world.step();
            if tick % 40 == 0 {
                for (id, (x, y)) in heroes(&world) {
                    let from = start.iter().find(|(other, _)| *other == id);
                    if from.is_some_and(|(_, (sx, sy))| (x - sx).abs() + (y - sy).abs() > 8)
                        && !away.contains(&id)
                    {
                        away.push(id);
                    }
                }
            }
        }
        let error = world.state().mission.as_ref().and_then(|m| m.error.clone());
        assert_eq!(error, None, "{}", file.file);
        for (id, _) in &start {
            assert!(
                away.contains(id),
                "{}: hero #{id} never left its fountain",
                file.file
            );
        }
        let last_hits: u32 = seats
            .iter()
            .filter_map(|o| world.state().farm.get(o))
            .map(|f| f.last_hits)
            .sum();
        assert!(last_hits > 0, "{}: no last hit", file.file);
        played += 1;
    }
    assert!(played > 0, "no shipped map plays its computer seats");
}
