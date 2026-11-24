//! Whatever maps the repository ships must start a match and pass the editor's playability
//! checks: room and flat dry ground for every start, and lanes wide enough for armies to
//! every start, camp and amber site. No test here names a shipped map.

use canopy_content::{Content, map};
use canopy_sim::{MatchSetup, Slot, SlotKind, World};
use std::{path::Path, sync::Arc};

fn data() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn shipped_maps_are_playable_and_armies_reach_everything() {
    let content = Arc::new(Content::load(data()).unwrap_or_else(|errors| panic!("{errors}")));
    for file in map::library(data()).unwrap_or_else(|errors| panic!("{errors}")) {
        let map = file.load().unwrap_or_else(|errors| panic!("{errors}"));
        // A map with game data of its own (D198) plays with it layered over the base.
        let package = canopy_content::package::Package::open(&file.path)
            .unwrap_or_else(|e| panic!("{}: {e}", file.file));
        let content = if canopy_content::campaign::has_content(&package) {
            let base =
                canopy_content::package::Package::open(&data().join(canopy_content::BASE_DIR))
                    .unwrap_or_else(|e| panic!("{e}"));
            Arc::new(
                Content::from_packages(&[base, package], canopy_content::assets::Files::Check)
                    .unwrap_or_else(|errors| panic!("{}: {errors}", file.file)),
            )
        } else {
            content.clone()
        };
        // Human seats: the computer players' navigation (built per player on load) is not
        // what this checks, and on large forest maps it is most of the time.
        let setup = MatchSetup {
            seed: 1,
            slots: map
                .player_starts
                .iter()
                .map(|s| Slot {
                    difficulty: Default::default(),
                    player: s.player - 1,
                    kind: SlotKind::Human,
                    name: None,
                    team: None,
                    hero: None,
                    race: None,
                })
                .collect(),
            ..Default::default()
        };
        let world = World::new(content.clone(), &map, setup)
            .unwrap_or_else(|error| panic!("{}: {}", file.file, error.0));
        canopy_sim::mapcheck::playable(&map, world.catalog(), world.terrain())
            .unwrap_or_else(|error| panic!("{}: {error}", file.file));
        canopy_sim::mapcheck::connected(&map, world.terrain())
            .unwrap_or_else(|error| panic!("{}: {error}", file.file));
    }
}
