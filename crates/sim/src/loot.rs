//! Loot (old `loot.ts`, `dropPosition.ts`): rolling a loot pool on the state's generator and
//! finding where a drop lands. Camps, breakables and dying heroes drop through it.

use crate::{
    entity::EntityId,
    spatial::{Spatial, Spot},
    state::State,
};
use canopy_content::Id;

/// Rings around a death site searched for a free drop cell.
const DROP_RINGS: i32 = 3;

/// Rolls a loot pool (old `rollLoot`): each roll picks an entry by weight; an empty entry
/// drops nothing.
pub fn roll(state: &mut State, pool: &canopy_content::game::LootPool) -> Vec<Id> {
    let total: u32 = pool.entries.iter().map(|e| e.weight).sum();
    let mut items = Vec::new();
    if total == 0 {
        return items;
    }
    for _ in 0..pool.rolls {
        let mut draw = state.random_below(total);
        for entry in &pool.entries {
            if draw < entry.weight {
                if let Some(item) = &entry.item {
                    items.push(item.clone());
                }
                break;
            }
            draw -= entry.weight;
        }
    }
    items
}

/// The nearest free cell around a death site, no item closer than one cell, reachable in
/// a straight line (old `dropPosition`); the site itself when everything is crowded.
pub fn drop_position(
    state: &State,
    spatial: &Spatial,
    origin: (i32, i32, Option<String>),
    except: EntityId,
) -> (i32, i32) {
    let deck = origin.2.as_deref().and_then(|s| spatial.deck_id(s));
    let from = Spot::new(origin.0, origin.1, deck).fixed();
    let items: Vec<(i32, i32)> = state
        .entities
        .iter()
        .filter(|e| e.item.is_some() && e.surface == origin.2)
        .map(|e| (e.position.x, e.position.y))
        .collect();
    let body = spatial.profiles.navigation_body;
    for r in 0..=DROP_RINGS {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() + dy.abs() != r {
                    continue;
                }
                let p = Spot::new(origin.0 + dx, origin.1 + dy, deck);
                let crowded = items.iter().any(|&(x, y)| {
                    let (ix, iy) = (
                        i64::from(x) - i64::from(p.x) * 1000,
                        i64::from(y) - i64::from(p.y) * 1000,
                    );
                    ix * ix + iy * iy < 1_000_000
                });
                if spatial.free(p, Some(except), None, None)
                    && spatial.clear_segment(from, p.fixed(), None, &body)
                    && !crowded
                {
                    return (p.x, p.y);
                }
            }
        }
    }
    (origin.0, origin.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::game::{LootEntry, LootPool};

    #[test]
    fn rolls_follow_the_generator_and_reject_biased_draws() {
        let mut state = State::new(7);
        let pool = LootPool {
            rolls: 3,
            max_tier: None,
            entries: vec![
                LootEntry {
                    item: Some(Id::new("item.a").unwrap()),
                    weight: 3,
                },
                LootEntry {
                    item: None,
                    weight: 1,
                },
            ],
        };
        let mut again = State::new(7);
        assert_eq!(roll(&mut state, &pool), roll(&mut again, &pool));
        assert_eq!(state.random, again.random);
        // Every value below the bound is reachable and nothing at or above it.
        let mut seen = [false; 6];
        for _ in 0..200 {
            seen[state.random_below(6) as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
    }
}
