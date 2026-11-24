//! Who sees or hears what a script presents (docs/scripting.md "Audiences", D202):
//! everyone, observers included, or some players. Cues (sounds, pings, floating text,
//! camera moves, selections), interface settings, objectives, lines and who may skip a
//! scene all take one; there is no "local player".

use serde::{Deserialize, Serialize};

/// Everyone (no player named), or the zero-based players named, sorted and without
/// repeats. An observer is reached only by everyone's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Audience(Vec<u8>);

impl Audience {
    pub const EVERYONE: Self = Self(Vec::new());

    /// The players named; `None` when none are.
    pub fn players(mut players: Vec<u8>) -> Option<Self> {
        players.sort_unstable();
        players.dedup();
        (!players.is_empty()).then_some(Self(players))
    }

    pub fn is_everyone(&self) -> bool {
        self.0.is_empty()
    }

    /// The players named: empty for everyone.
    pub fn named(&self) -> &[u8] {
        &self.0
    }

    /// Whether a viewer sees it: a zero-based player, or an observer (`None`).
    pub fn reaches(&self, viewer: Option<u8>) -> bool {
        self.is_everyone() || viewer.is_some_and(|p| self.0.contains(&p))
    }

    /// Whether someone is in both.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.is_everyone() || other.is_everyone() || self.0.iter().any(|p| other.0.contains(p))
    }

    /// Whether everyone it reaches, `other` reaches too.
    pub fn within(&self, other: &Self) -> bool {
        other.is_everyone() || (!self.is_everyone() && self.0.iter().all(|p| other.0.contains(p)))
    }
}

/// The audience member a view is for: a seated player, else (an observer, nobody) `None`.
pub fn viewer(owner: Option<canopy_content::placement::Owner>) -> Option<u8> {
    match owner {
        Some(canopy_content::placement::Owner::Player(p)) => Some(p),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_reaches_observers_and_players_only_themselves() {
        let some = Audience::players(vec![2, 0, 2]).unwrap();
        assert_eq!(some.named(), [0, 2]);
        assert!(Audience::EVERYONE.reaches(None) && Audience::EVERYONE.reaches(Some(5)));
        assert!(some.reaches(Some(2)) && !some.reaches(Some(1)) && !some.reaches(None));
        assert!(Audience::players(Vec::new()).is_none());
        let other = Audience::players(vec![1]).unwrap();
        assert!(!some.overlaps(&other) && some.overlaps(&Audience::EVERYONE));
        assert!(other.within(&Audience::EVERYONE) && !Audience::EVERYONE.within(&other));
        assert!(Audience::players(vec![2]).unwrap().within(&some));
    }
}
