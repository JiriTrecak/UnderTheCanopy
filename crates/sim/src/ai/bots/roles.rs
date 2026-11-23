//! Positions (OpenHyperAI's `aba_role`): 1 the safe-lane carry, 2 mid, 3 the offlaner, 4
//! and 5 the supports of the off and safe lanes. A side's hero seats are its players that
//! own no structures (the colony that owns its towers is not one), in seat order: the first
//! plays mid, the next the safe lane (its left: both sides' left lanes face the other's
//! right), the next the offlane, then a support to the safe lane and one to the offlane,
//! and so on for larger sides. A three-hero side has no supports, so its offlaner takes
//! their duties (wards, answering a defence first, the gank from level 4).

use crate::{ai::frame::Frame, teams::Relation};
use canopy_content::{game::Kind, placement::Owner};

/// A hero seat's lane (0 middle, 1 left, 2 right), position (1 to 5) and whether it does
/// a support's work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Role {
    pub lane: u8,
    pub pos: u8,
    pub support: bool,
}

/// The hero seats on `owner`'s side, ascending.
pub fn seats(f: &Frame, owner: Owner) -> Vec<u8> {
    let teams = f.input.senses().teams;
    let builders: Vec<Owner> = f
        .all
        .iter()
        .filter(|k| f.def(k).kind == Kind::Building)
        .map(|k| k.owner)
        .collect();
    let mut out: Vec<u8> = teams
        .owners()
        .iter()
        .filter(|&&o| matches!(teams.relation(owner, o), Relation::Own | Relation::Ally))
        .filter(|o| !builders.contains(o))
        .filter_map(|o| match o {
            Owner::Player(p) => Some(*p),
            Owner::Nobody => None,
        })
        .collect();
    out.sort_unstable();
    out
}

/// The role of `owner`'s hero.
pub fn of(f: &Frame, owner: Owner) -> Role {
    let all = seats(f, owner);
    let i = match owner {
        Owner::Player(p) => all.iter().position(|&s| s == p).unwrap_or(0),
        Owner::Nobody => 0,
    };
    let (lane, pos) = match i % 5 {
        0 => (0, 2),
        1 => (1, 1),
        2 => (2, 3),
        3 => (1, 5),
        _ => (2, 4),
    };
    // Past five a side, the rest support their lanes.
    let pos = if i >= 5 { 4 + (i % 2) as u8 } else { pos };
    let support = pos >= 4 || pos == 3 && all.len() <= 3;
    Role { lane, pos, support }
}
