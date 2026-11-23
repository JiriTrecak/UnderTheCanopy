//! 32 players (D218): a skirmish with a computer on every one of 32 starts runs, every
//! player owns its own base, sight and alliances hold for player 32, and the match plays
//! the same twice and across a save. A 33rd seat is refused. Test-owned content and map.

mod ai_fixture;
mod terrain_fixture;

use ai_fixture::{HALL, content};
use canopy_content::{
    map::UtcMap,
    placement::{MAX_PLAYERS, Owner},
};
use canopy_sim::{
    MatchSetup, Slot, SlotKind, World,
    entity::EntityId,
    teams::{Relation, Teams},
};
use serde_json::json;

/// 32 starts in 4 rows of 8 on the building lattice, 30 cells apart in a row.
fn map() -> UtcMap {
    let starts: Vec<_> = (0..MAX_PLAYERS)
        .map(|i| {
            let (column, row) = (f64::from(i % 8), f64::from(i / 8));
            json!({
                "player": i + 1, "x": 21.5 + 30.0 * column, "z": 29.5 + 64.0 * row,
                "setup": "setup.test", "mainFort": format!("start.player.{}/main-fort", i + 1),
            })
        })
        .collect();
    let document = json!({
        "v": 3, "size": 256, "name": "Thirty-two", "stamps": [],
        "playerStarts": starts, "entities": [], "camps": [],
        "authoring": {
            "version": 1,
            "terrain": terrain_fixture::terrain(|_, _| 0.0, |_, _| -1.0),
            "objects": [],
        },
    });
    UtcMap::from_value(document, "players32.utcmap").unwrap_or_else(|errors| panic!("{errors}"))
}

/// A computer on every start; `teams` gives some players a team (the rest play alone).
fn setup(players: u8, teams: &[(u8, u8)]) -> MatchSetup {
    MatchSetup {
        seed: 32,
        slots: (0..players)
            .map(|player| Slot {
                difficulty: Default::default(),
                player,
                kind: SlotKind::Ai,
                name: None,
                team: teams.iter().find(|t| t.0 == player).map(|t| t.1),
                hero: None,
                race: None,
            })
            .collect(),
        ..Default::default()
    }
}

/// Player `player`'s hall.
fn hall(world: &World, player: u8) -> EntityId {
    let owner = Owner::Player(player);
    world
        .state()
        .entities
        .iter()
        .find(|e| e.owner == owner && world.catalog().id(e.definition).as_str() == HALL)
        .unwrap_or_else(|| panic!("player {} has a hall", player + 1))
        .id
}

fn sees(world: &World, player: u8, id: EntityId) -> bool {
    let entity = world.state().entities.get(id).expect("entity");
    world.sight().visible(Owner::Player(player), entity)
}

#[test]
fn thirty_two_players_play_a_skirmish() {
    let map = map();
    let last = MAX_PLAYERS - 1;
    let mut world =
        World::new(content(), &map, setup(MAX_PLAYERS, &[])).unwrap_or_else(|e| panic!("{e}"));
    // Every player owns one hall of its own, at its own start.
    let halls: Vec<EntityId> = (0..MAX_PLAYERS).map(|p| hall(&world, p)).collect();
    let mut distinct = halls.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), 32, "32 distinct halls");
    // Free for all: 32 teams, so player 32's sight is the 32nd team bit.
    assert_eq!(world.vision().teams().teams().len(), 32);
    let teams = Teams::new(world.setup());
    assert_eq!(
        teams.relation(Owner::Player(last), Owner::Player(last - 1)),
        Relation::Enemy
    );
    let mut prints = Vec::new();
    for tick in 1..=240 {
        world.step();
        if tick % 40 == 0 {
            prints.push(world.fingerprint());
        }
    }
    // Player 32 sees its own hall, not player 31's beside it nor player 1's far away.
    assert!(sees(&world, last, halls[usize::from(last)]));
    assert!(!sees(&world, last, halls[usize::from(last - 1)]));
    assert!(!sees(&world, last, halls[0]));
    assert!(sees(&world, 0, halls[0]) && !sees(&world, 0, halls[usize::from(last)]));
    world
        .vision()
        .verify(
            world.state(),
            world.catalog(),
            world.terrain(),
            &canopy_sim::vision::Current,
        )
        .unwrap_or_else(|e| panic!("{e}"));

    // The same match again plays identically, and so does its save from here on.
    let mut again = World::new(content(), &map, setup(MAX_PLAYERS, &[])).unwrap();
    let mut prints_again = Vec::new();
    for tick in 1..=240 {
        again.step();
        if tick % 40 == 0 {
            prints_again.push(again.fingerprint());
        }
    }
    assert_eq!(prints, prints_again, "the match replays identically");
    let text = serde_json::to_string(&world.save()).expect("save");
    let mut restored =
        World::restore(content(), &map, serde_json::from_str(&text).expect("load")).unwrap();
    for _ in 0..40 {
        world.step();
        restored.step();
    }
    assert_eq!(world.fingerprint(), restored.fingerprint(), "after a save");
}

#[test]
fn player_32_shares_sight_with_its_ally() {
    let map = map();
    let last = MAX_PLAYERS - 1;
    // Players 31 and 32 play as one team; everyone else alone.
    let mut world = World::new(
        content(),
        &map,
        setup(MAX_PLAYERS, &[(last - 1, 9), (last, 9)]),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let teams = Teams::new(world.setup());
    assert_eq!(
        teams.relation(Owner::Player(last), Owner::Player(last - 1)),
        Relation::Ally
    );
    assert_eq!(
        teams.relation(Owner::Player(last), Owner::Player(0)),
        Relation::Enemy
    );
    world.step();
    let ally = hall(&world, last - 1);
    let enemy = hall(&world, last - 2);
    assert!(sees(&world, last, ally), "player 32 sees its ally's hall");
    assert!(!sees(&world, last, enemy), "but not player 30's");
}

#[test]
fn a_33rd_player_is_refused() {
    let map = map();
    let refusal = |setup: MatchSetup| match World::new(content(), &map, setup) {
        Ok(_) => panic!("a world"),
        Err(e) => e.to_string(),
    };
    let error = refusal(setup(MAX_PLAYERS + 1, &[]));
    assert!(error.contains("player.33"), "{error}");
    let mut twice = setup(2, &[]);
    twice.slots[1].player = 0;
    let error = refusal(twice);
    assert!(error.contains("player.1 "), "one player, one seat: {error}");
}
