//! A map's mission compiled for the simulation: the script and everything it names.

use super::{
    names::Layouts,
    sandbox::{self, Libraries, Program},
};
use crate::setup::MatchSetup;
use canopy_content::{
    map::{Mission, Objective, Region, UtcMap},
    placement::{Camp, Owner, Placement},
};

/// Immutable for the match but for its teams' alliances; rebuilt from the map on restore.
#[derive(Debug, Clone)]
pub struct Script {
    pub mission: Mission,
    /// The map's placements, script-activated ones included, sorted by id. Scripts address
    /// entities by placement id; numeric entity ids stay private.
    placements: Vec<Placement>,
    camps: Vec<Camp>,
    /// Owners in the match: players with a start, the mission's computer players and
    /// the setup's slots.
    owners: Vec<Owner>,
    /// Cells per side.
    pub size: u32,
    /// The match's teams (`team`, `players`).
    pub teams: crate::teams::Teams,
    /// The zero-based players people play, and those computers play.
    humans: Vec<u8>,
    computers: Vec<u8>,
    /// Scenery objects scripts may hide (`Doodad`, D204) by id: asset and cell.
    pub doodads: std::collections::BTreeMap<String, Doodad>,
    /// The mission's regions by id: their index in its list.
    regions: std::collections::BTreeMap<String, usize>,
    /// The script compiled with the libraries it may require, at its first run.
    program: std::sync::OnceLock<Result<Program, String>>,
    /// The node paths of the map's layouts, read at the first call that names one.
    layouts: std::sync::OnceLock<Layouts>,
}

/// A scenery object as scripts see it.
#[derive(Debug, Clone, PartialEq)]
pub struct Doodad {
    pub asset: String,
    pub x: f64,
    pub y: f64,
}

impl Script {
    /// The map's mission, if it has one. Its script must compile.
    pub fn new(map: &UtcMap, setup: &MatchSetup) -> Result<Option<Self>, String> {
        let Some(mission) = &map.mission else {
            return Ok(None);
        };
        if !mission.script.is_empty() {
            sandbox::validate(&mission.script)?;
        }
        let mut placements = map.entities.clone();
        placements.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Some(Self {
            mission: mission.clone(),
            placements,
            camps: map.camps.clone(),
            owners: map
                .player_starts
                .iter()
                .map(|s| s.owner())
                .chain(
                    mission
                        .players
                        .iter()
                        .map(|p| Owner::Player(p.player.saturating_sub(1))),
                )
                .chain(setup.slots.iter().map(|s| Owner::Player(s.player)))
                .collect(),
            size: map.size,
            teams: crate::teams::Teams::new(setup),
            humans: setup
                .slots
                .iter()
                .filter(|s| s.kind == crate::setup::SlotKind::Human)
                .map(|s| s.player)
                .collect(),
            computers: setup
                .slots
                .iter()
                .filter(|s| s.kind == crate::setup::SlotKind::Ai)
                .map(|s| s.player)
                .collect(),
            doodads: Default::default(),
            regions: mission
                .regions
                .iter()
                .enumerate()
                .rev()
                .map(|(i, r)| (r.id.clone(), i))
                .collect(),
            program: Default::default(),
            layouts: Default::default(),
        }))
    }

    /// The scenery objects scripts may hide, from the compiled terrain.
    pub fn with_doodads(mut self, stamps: &[canopy_content::map::Stamp]) -> Self {
        self.doodads = stamps
            .iter()
            .map(|s| {
                let d = Doodad {
                    asset: s.asset.clone(),
                    x: s.x,
                    y: s.y,
                };
                (s.id.clone(), d)
            })
            .collect();
        self
    }

    pub fn placement(&self, id: &str) -> Option<&Placement> {
        self.placements
            .binary_search_by(|p| p.id.as_str().cmp(id))
            .ok()
            .map(|index| &self.placements[index])
    }

    /// Every placement, script-activated ones included, by id.
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }

    pub fn camp(&self, id: &str) -> Option<&Camp> {
        self.camps.iter().find(|c| c.id == id)
    }

    /// The camp a placement belongs to.
    pub fn camp_of(&self, placement: &str) -> Option<&Camp> {
        self.camps
            .iter()
            .find(|c| c.members.iter().any(|m| m == placement))
    }

    pub fn region(&self, id: &str) -> Option<&Region> {
        self.regions.get(id).map(|&i| &self.mission.regions[i])
    }

    /// The script compiled once for the match, with `libraries` (the content's, D205).
    pub fn program(&self, libraries: &Libraries) -> Result<&Program, String> {
        self.program
            .get_or_init(|| Program::compile(&self.mission.script, libraries))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// The node paths of the map's own layouts.
    pub fn layouts(&self) -> &Layouts {
        self.layouts
            .get_or_init(|| Layouts::new(&self.mission.interface))
    }

    pub fn objectives(&self) -> &[Objective] {
        self.mission.objectives.as_deref().unwrap_or_default()
    }

    pub fn objective(&self, id: &str) -> Option<&Objective> {
        self.objectives().iter().find(|o| o.id == id)
    }

    /// The zero-based players people play.
    pub fn humans(&self) -> &[u8] {
        &self.humans
    }

    /// Whether a computer takes the zero-based player's lobby seat, whoever drives it (the
    /// skirmish AI or the map's script).
    pub fn computer(&self, player: u8) -> bool {
        self.computers.contains(&player)
    }

    /// Nobody, or a player in the match (a start, a computer player of the mission or a
    /// slot).
    pub fn seats(&self, owner: Owner) -> bool {
        owner == Owner::Nobody || self.owners.contains(&owner)
    }
}
