//! The Patch tool (D169): a procedural patch of forest floor as one map object.
//!
//! A patch is an outline (a blob painted with a round brush: the union of strokes, Shift
//! cutting, its outline smoothed), a recipe (`landscape/patches/`), a seed and a density
//! (`canopy_content::map::Patch`, in the map's `patches.json`). What it makes is ordinary
//! content: scenery in `scenery.json` and ground details (D133) in `details.json`, each
//! tagged with the patch's id, so the game needs nothing of its own for it.
//!
//! **The gradient.** Every piece knows how far it stands in from the patch's edge, in
//! metres, jittered by gentle noise so the recipe's bands wander instead of making
//! rings: the edge band is light and small, further in the bands fill up and grow, and
//! the core holds the big pieces; a small patch never reaches its core. Bigger bands
//! are laid first, so the small pieces fill round them. Pieces obey the Scatter brush's
//! rules (D164, [`super::scatter::Ground`]): one kind of ground and level under each
//! footprint, never across the play/frame edge, out of starts, buildings and other
//! scenery's blockers, apart by their footprints.
//!
//! **Its ground** is the recipe's ground bands: soft stains and moss from the map's
//! biome's detail sets, thinning and shrinking towards the edge. They are details tagged
//! with the patch, so they go with it whatever was painted since.
//!
//! **One object.** Changing the outline, recipe, density or seed makes the patch again
//! in place, deterministically: chances come from the seed and each candidate's place on
//! a world grid, so the same inputs make the same pieces, and painting more onto an
//! outline leaves the pieces far from the change where they were. Deleting it takes
//! everything it made, in one undo step. A piece moved or turned by hand (Select,
//! Alt-click picks one piece) leaves its patch and stays as plain scenery.

mod edit;
mod make;
mod shape;
mod tool;

pub use edit::*;
pub use make::*;
pub use shape::*;
pub use tool::*;

/// The widest brush, metres.
pub const WIDEST: f32 = 48.0;
/// The finest the outline is traced at, metres.
const RESOLUTION: f32 = 0.5;
/// The most samples one trace takes; a larger patch is traced coarser.
const MOST_SAMPLES: f32 = 2_000_000.0;
/// How far the outline is smoothed, in samples (a box blur run twice).
const SMOOTH: usize = 2;
/// How far a simplified outline may stray from the traced one, metres.
const SIMPLIFY: f32 = 0.2;
/// Rings smaller than this go, square metres.
const SMALLEST: f32 = 6.0;
/// How large wandering features are, metres.
const WANDER_SCALE: f32 = 13.0;
/// A live preview of the pieces is drawn while a patch takes less than this to make.
const LIVE: f32 = 60.0;
/// The share of a piece's footprint other bands' pieces keep their middles out of.
const CORE: f32 = 0.35;

/// An outline: rings of world points (x, z), filled even-odd.
pub type Rings = Vec<Vec<[f32; 2]>>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::scatter::Ground;
    use canopy_content::map::MAP_HALO;
    use canopy_content::map::Patch;
    use canopy_content::map::paint::PAINT_PER_CELL;
    use canopy_content::patch::PatchRecipe;
    use serde_json::json;
    use std::f32::consts::PI;

    fn circle(x: f32, z: f32, r: f32) -> Rings {
        brushed(&Vec::new(), &[[x, z]], r, false)
    }

    /// A flat open map of 256 cells.
    fn ground() -> Ground {
        let blocks = canopy_content::map::blocks::Blocks::flat(256);
        Ground::bare(256, blocks)
    }

    /// The test's recipe: small pieces in the outer 8 m, big ones from 20 m in.
    fn recipe() -> PatchRecipe {
        serde_json::from_value(json!({
            "id": "patch.test", "name": "Test", "wander": 2, "fade": 1,
            "bands": [
                {"to": 8, "blend": 2, "cover": 0.4, "pieces": [{"scenery": "scenery.small"}]},
                {"from": 20, "blend": 2, "cover": 0.3, "pieces": [{"scenery": "scenery.big"}]}
            ]
        }))
        .unwrap()
    }

    fn laid(rings: &Rings, seed: u64) -> Made {
        let patch = Patch {
            id: "patch-1".into(),
            recipe: "patch.test".into(),
            seed,
            density: 1.0,
            outline: outline_of(rings),
            painted: Vec::new(),
        };
        lay(&ground(), &[], &recipe(), &patch, |band| {
            let id = band.pieces[0].scenery.clone();
            let radius = if id == "scenery.big" { 4.0 } else { 0.8 };
            Ok((
                vec![Kind {
                    scenery: id,
                    weight: 1.0,
                    radius,
                }],
                [0.8, 1.2],
            ))
        })
    }

    #[test]
    fn small_pieces_line_the_edge_and_big_ones_fill_the_core() {
        let rings = circle(128.0, 128.0, 50.0);
        let made = laid(&rings, 3);
        let depth = |p: &Piece| edge_distance(&rings, p.x, p.z);
        let small: Vec<&Piece> = made
            .pieces
            .iter()
            .filter(|p| p.scenery == "scenery.small")
            .collect();
        let big: Vec<&Piece> = made
            .pieces
            .iter()
            .filter(|p| p.scenery == "scenery.big")
            .collect();
        assert!(
            small.len() > 40 && big.len() > 10,
            "{} small, {} big",
            small.len(),
            big.len()
        );
        // Bands end within their blend and the wander either side.
        assert!(
            small.iter().all(|p| depth(p) < 8.0 + 1.0 + 2.0),
            "small deep in"
        );
        assert!(
            big.iter().all(|p| depth(p) > 20.0 - 1.0 - 2.0),
            "big at the edge"
        );
        for p in &made.pieces {
            assert!(inside(&rings, p.x, p.z));
        }
        // A small patch never reaches its core.
        let little = laid(&circle(128.0, 128.0, 14.0), 3);
        assert!(!little.pieces.is_empty());
        assert!(little.pieces.iter().all(|p| p.scenery == "scenery.small"));
    }

    #[test]
    fn the_same_patch_makes_the_same_and_painting_far_away_keeps_the_rest() {
        let rings = circle(80.0, 80.0, 30.0);
        let made = laid(&rings, 5);
        assert_eq!(laid(&rings, 5), made);
        assert_ne!(laid(&rings, 6), made);
        // Another blob of the same outline far off: the first blob's pieces stay put.
        let more = brushed(&rings, &[[190.0, 190.0]], 20.0, false);
        assert_eq!(more.len(), 2);
        let grown = laid(&more, 5);
        let near: Vec<&Piece> = grown
            .pieces
            .iter()
            .filter(|p| (p.x - 80.0).hypot(p.z - 80.0) < 40.0)
            .collect();
        assert_eq!(near.len(), made.pieces.len());
        assert!(made.pieces.iter().all(|p| near.contains(&p)));
    }

    #[test]
    fn soil_goes_with_its_patch_whoever_painted_over_it() {
        let side = 81;
        let mut paint = Soils {
            side,
            layers: Vec::new(),
            owned: Default::default(),
        };
        let halo = (MAP_HALO * PAINT_PER_CELL) as usize;
        let at = |i: usize| halo * side + halo + i;
        paint.lay("a", 5, &[([0, 0], 255), ([1, 0], 200), ([2, 0], 100)]);
        paint.lay("b", 5, &[([2, 0], 255), ([3, 0], 50)]);
        assert_eq!(paint.layers.len(), 5);
        assert_eq!(paint.layers[4][at(2)], 255);
        let kept = paint.owned["b"].1.clone();
        assert_eq!(runs(&kept, side), [[0, 2, 1, 100], [0, 3, 1, 0]]);
        assert_eq!(unruns(&runs(&kept, side), side), kept);
        paint.take("a");
        assert_eq!(paint.layers[4][at(0)], 0);
        assert_eq!(paint.layers[4][at(1)], 0);
        assert_eq!(paint.layers[4][at(2)], 255, "b still paints it");
        paint.take("b");
        assert_eq!(paint.layers[4][at(2)], 0);
        assert_eq!(paint.layers[4][at(3)], 0);
    }

    #[test]
    fn a_dab_traces_a_smooth_round_outline() {
        let rings = circle(50.0, 40.0, 10.0);
        assert_eq!(rings.len(), 1);
        let a = area(&rings);
        assert!((a - PI * 100.0).abs() < PI * 100.0 * 0.06, "{a}");
        assert!(inside(&rings, 50.0, 40.0));
        assert!(!inside(&rings, 61.0, 40.0));
        assert!((edge_distance(&rings, 50.0, 40.0) - 10.0).abs() < 0.6);
        // Simplified, not a sample every half metre.
        assert!(rings[0].len() < 60, "{} points", rings[0].len());
    }

    #[test]
    fn strokes_add_and_cut_and_cutting_everything_leaves_nothing() {
        let a = circle(50.0, 50.0, 10.0);
        let joined = brushed(&a, &[[50.0, 50.0], [80.0, 50.0]], 6.0, false);
        assert_eq!(joined.len(), 1);
        assert!(inside(&joined, 78.0, 50.0));
        let holed = brushed(&a, &[[50.0, 50.0]], 3.0, true);
        assert_eq!(holed.len(), 2);
        assert!(!inside(&holed, 50.0, 50.0));
        assert!(inside(&holed, 50.0, 57.0));
        let area_holed = area(&holed);
        assert!(
            (area_holed - PI * (100.0 - 9.0)).abs() < 25.0,
            "{area_holed}"
        );
        assert!(brushed(&a, &[[50.0, 50.0]], 14.0, true).is_empty());
        // Apart, two blobs are two rings of one outline.
        let two = brushed(&a, &[[100.0, 50.0]], 5.0, false);
        assert_eq!(two.len(), 2);
    }

    #[test]
    fn the_band_window_and_wander_keep_their_ends() {
        let rings = circle(0.0, 0.0, 30.0);
        let depth = Depth {
            rings: &rings,
            wander: 3.0,
            fade: 2.0,
            seed: 5,
        };
        let (d, wandered, fade) = depth.at(0.0, 0.0).unwrap();
        assert!((d - 30.0).abs() < 1.0);
        assert!((wandered - d).abs() <= 3.0);
        assert_eq!(fade, 1.0);
        assert!(depth.at(40.0, 0.0).is_none());
        // Near the edge everything thins out.
        let (d, _, edge) = depth.at(28.8, 0.0).unwrap();
        assert!(d < 1.5, "{d}");
        assert!((edge - smoothstep(0.0, 2.0, d)).abs() < 1e-6 && edge < 0.9);
    }
}
