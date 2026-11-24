//! Whatever maps the repository ships must start a match and pass the editor's playability
//! checks: room and flat dry ground for every start, and lanes wide enough for armies to
//! every start, camp and amber site. No test here names a shipped map.

use crate::shipped;
use canopy_sim::{MatchSetup, Slot, SlotKind, World};

#[test]
fn shipped_maps_are_playable_and_armies_reach_everything() {
    shipped::each(|shipped| {
        let (file, map, content) = (&shipped.file, &shipped.map, &shipped.content);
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
        let world = World::new(content.clone(), map, setup)
            .unwrap_or_else(|error| panic!("{}: {}", file.file, error.0));
        canopy_sim::mapcheck::playable(map, world.catalog(), world.terrain())
            .unwrap_or_else(|error| panic!("{}: {error}", file.file));
        canopy_sim::mapcheck::connected(map, world.terrain())
            .unwrap_or_else(|error| panic!("{}: {error}", file.file));
    });
}
