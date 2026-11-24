//! Rock kits along the walls (D193): the wall segments chained into runs along one wall
//! look, each run's line smoothed into a curve and laid on the drawn curve it follows
//! (D196), and the kit's face rocks, lip slabs and rubble laid along it, a pure function of
//! the map and the biome. Render only.
//!
//! - **Runs** ([`runs::chains`]): segments joined end to start along one wall look (painted walls
//!   split runs), open or closed; a run's line is its segments' faces ([`runs::run_line`]).
//! - **Rounding** ([`runs::round`]): the 45° turns of a rim are eased before the rocks stand, so
//!   the wall bends round a plateau.
//! - **Rocks** ([`rocks::rocks_along`]): ZeroSpace's Canyon, measured: face rocks about a metre
//!   apart, lip slabs along the top edge, rubble at the foot; a ramp's side is the same
//!   wall, tilted.

mod rocks;
mod runs;

pub(super) use runs::round;

use super::walls::Segment;
use canopy_content::map::outline::Stretches;
use canopy_render::environment::KitLook;
use canopy_render::terrain::rocks::{RockKit, RockLayout, RockTops};
use glam::Vec2;
use rocks::{Edges, rocks_along};
use runs::{chains, run_line};

/// What the wall's segments are for the kits: the kit each segment's look has (none: the
/// clean wall, or a wall falling into a void).
pub(super) struct Input<'a> {
    pub segments: &'a [Segment],
    pub kit_of: Vec<Option<usize>>,
    pub kits: Vec<&'a KitLook>,
    /// The ground as the blocks made it (before any wall sinks it): a rock kit's rocks and
    /// slabs take their wall's top from it.
    pub ground: Option<&'a super::cells::Heights<'a>>,
    /// Where the map's outlines run (D191): a rock kit's rocks take the seed of the stretch
    /// they stand along.
    pub stretches: &'a Stretches,
    /// The curves the ground's edges were drawn from (D191), each point with its direction:
    /// a rock kit's line follows them where a wall runs along one (D196).
    pub curves: &'a [(Vec2, Vec2)],
}

/// The rocks of every kit, and which segments they cover (every segment of a run that took
/// rocks: its wall's sheet stands behind them, its top is the ground's own).
pub(super) struct Placed {
    pub layout: RockLayout,
    pub covered: Vec<bool>,
}

pub(super) fn place(input: &Input) -> Placed {
    let _span = tracing::info_span!("blocks_kits").entered();
    let segments = input.segments;
    let mut covered = vec![false; segments.len()];
    let edges = Edges::new(input.curves, input.ground);
    let kit = |k: &KitLook, tops| RockKit {
        rock: k.rock.clone(),
        pieces: Vec::new(),
        tops,
    };
    let mut faces: Vec<RockKit> = input.kits.iter().map(|k| kit(k, RockTops::Bare)).collect();
    // The lip slabs, a kit of their own: their tops take the ground (D193).
    let mut slabs: Vec<RockKit> = input
        .kits
        .iter()
        .map(|k| kit(k, RockTops::Ground))
        .collect();
    for (kit_index, run, closed) in chains(segments, &input.kit_of) {
        // The rocks lie along the run as one spline (a ramp's sides as much as a cliff's, and
        // on along the tails where the drop gives out, sinking into the ground): every
        // segment of the run is theirs.
        let rock = &mut faces[kit_index];
        let before = rock.pieces.len();
        if let Some(line) = run_line(segments, &run, closed) {
            rocks_along(
                &input.kits[kit_index].rocks,
                &line,
                &edges,
                input.ground,
                input.stretches,
                &mut rock.pieces,
                &mut slabs[kit_index].pieces,
            );
        }
        if rock.pieces.len() > before {
            for &i in &run {
                covered[i] = true;
            }
        }
    }
    faces.extend(slabs);
    Placed {
        layout: RockLayout {
            kits: faces.into_iter().filter(|k| !k.pieces.is_empty()).collect(),
        },
        covered,
    }
}

#[cfg(test)]
pub(super) mod tests;
