use super::*;
use crate::map::blocks::{BASE_HEIGHT, DEEP_BED, LEVEL_HEIGHT, WATER_BELOW};
use crate::map::ramp::Edges;
use crate::map::{MAP_HALO, TerrainData};

fn circle(id: &str, cx: f32, cz: f32, r: f32, n: usize, level: u8) -> Outline {
    Outline {
        id: id.into(),
        points: (0..n)
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                [cx + r * a.cos(), cz + r * a.sin()]
            })
            .collect(),
        sharp: Vec::new(),
        level,
        kind: OutlineKind::Ground,
        settings: BTreeMap::new(),
    }
}

/// `blocks` changed by `change` as the editor commits it: laid again, then made.
fn commit(blocks: &mut Blocks, change: impl FnOnce(&mut Blocks)) -> TerrainData {
    let prior = blocks.clone();
    change(blocks);
    blocks.settle_outlines(&prior);
    blocks.terrain(128)
}

fn vertex(t: &TerrainData, grid: &crate::map::grid::Grid, x: f32, z: f32) -> f32 {
    let n = t.vertices() as usize;
    let (vx, vz) = (
        (x.round() as i32 + MAP_HALO as i32) as usize,
        (z.round() as i32 + MAP_HALO as i32) as usize,
    );
    let i = (vz * n + vx) * 4;
    f32::from_le_bytes(grid.0[i..i + 4].try_into().unwrap())
}

fn height(t: &TerrainData, x: f32, z: f32) -> f32 {
    vertex(t, &t.heights, x, z)
}

fn water(t: &TerrainData, x: f32, z: f32) -> f32 {
    vertex(t, &t.water_heights, x, z)
}

fn cell(blocks: &Blocks, x: f32, z: f32) -> Block {
    let (cx, cz) = blocks.column_at(x, z);
    blocks.at(cx, cz)
}

const TOP: f32 = BASE_HEIGHT + 2.0 * LEVEL_HEIGHT;
const PLAIN: f32 = BASE_HEIGHT + LEVEL_HEIGHT;

/// A ramp on a round plateau's edge falls straight out from the curve, from the
/// plateau to the plain, whatever the angle; moving the outline's points moves it, and
/// a point added keeps it where it stands.
#[test]
fn a_ramp_on_an_outline_falls_out_from_the_curve_and_follows_it() {
    let mut blocks = Blocks::flat(128);
    let plateau = circle("p", 50.0, 64.0, 20.0, 8, 2);
    let before = commit(&mut blocks, |b| b.outlines = vec![plateau.clone()]);
    // At point 1, 45° round: falling south-east.
    let ramp = EdgeRamp {
        outline: "p".into(),
        along: 1.0,
        width: 10,
        length: 16,
        cut: 0,
        edges: Edges::Straight,
        direction: Direction::Out,
    };
    let o = &blocks.outlines[0];
    assert_eq!(edge_fit(&blocks, &ramp, o, &[]), Ok((2, 1)));
    let t = commit(&mut blocks, |b| b.curves.ramps = vec![ramp.clone()]);
    let (p, _) = blocks.outlines[0].at(1.0);
    let out = blocks.outlines[0].outward(1.0);
    let at = |s: f64| [(p[0] + out[0] * s) as f32, (p[1] + out[1] * s) as f32];
    // Down its middle: from the plateau's top to the plain, no step a wall.
    let mut previous = TOP + 0.01;
    for k in 0..=17 {
        let q = at(f64::from(k));
        let h = height(&t, q[0], q[1]);
        assert!(
            h <= previous + 0.2,
            "it climbs at {q:?}: {h} after {previous}"
        );
        assert!(previous - h < 0.9, "a step of {} at {q:?}", previous - h);
        previous = h;
    }
    let foot = at(18.0);
    assert_eq!(height(&t, foot[0], foot[1]), PLAIN);
    let middle = at(8.0);
    let h = height(&t, middle[0], middle[1]);
    assert!(h > PLAIN + 0.5 && h < TOP - 0.5, "halfway down: {h}");
    // The plateau beside it keeps its cliff.
    let (side, _) = blocks.outlines[0].at(2.0);
    let beyond = [side[0] as f32, side[1] as f32 + 3.0];
    assert_eq!(height(&t, beyond[0], beyond[1]), PLAIN);
    // The outline moved 20 m east: the ramp with it.
    let moved = commit(&mut blocks, |b| {
        b.outlines[0].points.iter_mut().for_each(|p| p[0] += 20.0)
    });
    let h = height(&moved, middle[0] + 20.0, middle[1]);
    assert!(h > PLAIN + 0.5 && h < TOP - 0.5, "moved, halfway down: {h}");
    let low = at(14.0);
    assert!(height(&t, low[0], low[1]) > PLAIN + 0.2);
    assert_eq!(
        height(&moved, low[0], low[1]),
        PLAIN,
        "gone from where it was"
    );
    // A point added before it: it keeps its place on the ground.
    let (was, _) = blocks.outlines[0].at(f64::from(blocks.curves.ramps[0].along));
    commit(&mut blocks, |b| b.outlines[0].insert(0, [99.0, 70.0]));
    let r = &blocks.curves.ramps[0];
    let (now, _) = blocks.outlines[0].at(f64::from(r.along));
    let gap = ((now[0] - was[0]).powi(2) + (now[1] - was[1]).powi(2)).sqrt();
    assert!(gap < 1.0, "it moved {gap} m");
    // Its outline back and itself removed, the ground as before.
    let back = commit(&mut blocks, |b| {
        b.outlines = vec![plateau.clone()];
        b.curves.ramps.clear();
    });
    assert_eq!(back.heights, before.heights);
}

/// The ground at world (`x`, `z`), bilinear between its vertices.
fn ground(t: &TerrainData, x: f32, z: f32) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (fx, fz) = (x - x0, z - z0);
    let h = |dx: f32, dz: f32| height(t, x0 + dx, z0 + dz);
    let top = h(0.0, 0.0) + (h(1.0, 0.0) - h(0.0, 0.0)) * fx;
    let bottom = h(0.0, 1.0) + (h(1.0, 1.0) - h(0.0, 1.0)) * fx;
    top + (bottom - top) * fz
}

/// A ramp on a round plateau runs back to its curve: across its whole ground, from the
/// plateau out over its top, the ground only falls, so no low ground is left between
/// the curve and the ramp (straight and natural, out of a plateau and into a hollow).
#[test]
fn a_ramp_on_a_round_outline_meets_its_curve() {
    let mut blocks = Blocks::flat(160);
    let ramp = |outline: &str, along: f32, width: u8, length: u8, edges, direction| EdgeRamp {
        outline: outline.into(),
        along,
        width,
        length,
        cut: 0,
        edges,
        direction,
    };
    let t = commit(&mut blocks, |b| {
        b.outlines = vec![
            circle("p", 50.0, 60.0, 20.0, 12, 2),
            circle("h", 112.0, 100.0, 22.0, 12, 0),
        ];
        b.curves.ramps = vec![
            ramp("p", 3.0, 10, 12, Edges::Natural, Direction::Out),
            ramp("p", 9.0, 8, 12, Edges::Straight, Direction::Out),
            ramp("h", 9.0, 10, 10, Edges::Natural, Direction::In),
        ];
    });
    assert!(
        ramp_problems(&blocks).is_empty(),
        "{:?}",
        ramp_problems(&blocks)
    );
    for laid in blocks.laid_ramps() {
        let f = laid.frame;
        let span = laid.span();
        // (Its outermost metre averages the spill's last centimetres with the plain.)
        let mut k = -span + 1.0;
        while k < span - 1.0 {
            let mut lowest = f32::MAX;
            let mut s = -6.0;
            while s <= 1.0 {
                let [x, z] = f.world(s, k);
                let h = ground(&t, x, z);
                assert!(
                    h <= lowest + 0.05,
                    "{:?} rises again at s {s}, t {k}: {h} after {lowest}",
                    laid.ramp.fall
                );
                lowest = lowest.min(h);
                s += 0.25;
            }
            k += 0.5;
        }
    }
    // Its back is raised only where the curve leaves low ground behind its top: the
    // round plateau's ramps have one, the hollow's (a concave edge for its top) none.
    let backs: Vec<f32> = blocks
        .laid_ramps()
        .iter()
        .map(|l| l.back.deepest())
        .collect();
    assert!(backs[0] > 1.0 && backs[1] > 0.3, "{backs:?}");
    assert_eq!(backs[2], 0.0);
}

/// Ramps on outlines refuse what they cannot stand on: too short, falling into the
/// plateau; one falling in climbs down into a hollow.
#[test]
fn a_ramp_on_an_outline_needs_a_drop_and_its_length() {
    let mut blocks = Blocks::flat(128);
    commit(&mut blocks, |b| {
        b.outlines = vec![circle("p", 64.0, 64.0, 20.0, 8, 3)]
    });
    let o = blocks.outlines[0].clone();
    let ramp = EdgeRamp {
        outline: "p".into(),
        along: 0.5,
        width: 8,
        length: 12,
        cut: 0,
        edges: Edges::Natural,
        direction: Direction::Out,
    };
    assert_eq!(
        edge_fit(&blocks, &ramp, &o, &[]),
        Err("Too short: needs 16 m".into())
    );
    let long = EdgeRamp {
        length: 20,
        ..ramp.clone()
    };
    assert_eq!(edge_fit(&blocks, &long, &o, &[]), Ok((3, 1)));
    let inward = EdgeRamp {
        direction: Direction::In,
        ..long.clone()
    };
    assert!(edge_fit(&blocks, &inward, &o, &[]).is_err());
    // A hollow at level 0: a ramp falls into it.
    let mut hollow = Blocks::flat(128);
    commit(&mut hollow, |b| {
        b.outlines = vec![circle("h", 64.0, 64.0, 24.0, 8, 0)]
    });
    let h = hollow.outlines[0].clone();
    let into = EdgeRamp {
        outline: "h".into(),
        length: 12,
        ..inward
    };
    assert_eq!(edge_fit(&hollow, &into, &h, &[]), Ok((1, 0)));
    // The check finds the short one.
    blocks.curves.ramps = vec![ramp];
    assert_eq!(ramp_problems(&blocks).len(), 1);
}

/// A lake: its cells water (shallow or deep by its depth), its surface and bed its own,
/// not the level's; without a lake a water outline is painted deep water.
#[test]
fn a_lake_takes_its_own_surface_and_depth() {
    let mut blocks = Blocks::flat(128);
    let mut pond = circle("pond", 64.0, 64.0, 12.0, 7, 1);
    pond.kind = OutlineKind::Water;
    let t = commit(&mut blocks, |b| b.outlines = vec![pond.clone()]);
    assert_eq!(cell(&blocks, 64.0, 64.0).kind, BlockKind::Deep);
    assert_eq!(water(&t, 64.0, 64.0), PLAIN - WATER_BELOW, "D141's water");
    assert_eq!(height(&t, 64.0, 64.0), PLAIN - DEEP_BED);
    // Its own surface and depth.
    let t = commit(&mut blocks, |b| {
        b.curves.lakes = vec![Lake {
            outline: "pond".into(),
            surface: 2.4,
            depth: 1.6,
        }]
    });
    assert_eq!(cell(&blocks, 64.0, 64.0).kind, BlockKind::Deep);
    assert_eq!(cell(&blocks, 64.0, 64.0).level, 1);
    assert_eq!(water(&t, 64.0, 64.0), 2.4);
    assert_eq!(water(&t, 70.0, 60.0), 2.4);
    assert!((height(&t, 64.0, 64.0) - 0.8).abs() < 1e-5);
    // Its bank is the plain's, a sheer edge; beyond it dry.
    assert_eq!(height(&t, 64.0, 40.0), PLAIN);
    assert!(water(&t, 64.0, 40.0) < -16.0);
    // Shallow when wading deep, at the level nearest a high surface.
    let t = commit(&mut blocks, |b| {
        b.curves.lakes[0] = Lake {
            outline: "pond".into(),
            surface: 5.0,
            depth: 0.4,
        }
    });
    assert_eq!(cell(&blocks, 64.0, 64.0).kind, BlockKind::Shallow);
    assert_eq!(cell(&blocks, 64.0, 64.0).level, 2);
    assert_eq!(water(&t, 64.0, 64.0), 5.0);
    assert!((height(&t, 64.0, 64.0) - 4.6).abs() < 1e-5);
    // Removed: the plain as it was.
    let t = commit(&mut blocks, |b| {
        b.outlines.clear();
        b.curves.lakes.clear();
    });
    assert_eq!(t, Blocks::flat(128).terrain(128));
}

fn river(points: Vec<[f32; 2]>, surface: Vec<f32>, width: f32, depth: f32) -> River {
    River {
        id: "r".into(),
        points,
        sharp: Vec::new(),
        surface,
        width: vec![width],
        depth: vec![depth],
    }
}

/// A river carves its channel, its surface sloping along it point to point, flowing
/// downhill; where it drops a level in two metres it is a waterfall with foam below.
#[test]
fn a_river_slopes_along_its_course_and_falls_where_it_drops() {
    // A plateau (level 2) west of x = 60, the plain east of it.
    let mut blocks = Blocks::flat(128);
    let h = MAP_HALO as i32;
    for z in 0..blocks.side as i32 {
        for x in 0..60 + h {
            blocks.set(x, z, Block::ground(2));
        }
    }
    let course = river(
        vec![
            [10.0, 64.0],
            [40.0, 64.0],
            [59.0, 64.0],
            [61.0, 64.0],
            [110.0, 64.0],
        ],
        vec![5.4, 5.0, 4.9, 2.1, 1.6],
        6.0,
        1.0,
    );
    let t = commit(&mut blocks, |b| b.curves.rivers = vec![course.clone()]);
    // Its cells water at the levels its surface lies in; the banks dry ground.
    assert!(cell(&blocks, 20.0, 64.0).kind.water());
    assert_eq!(cell(&blocks, 20.0, 64.0).level, 2);
    assert_eq!(cell(&blocks, 90.0, 64.0).level, 1);
    assert_eq!(cell(&blocks, 20.0, 70.0), Block::ground(2), "its bank");
    assert_eq!(cell(&blocks, 60.0, 64.0).kind, BlockKind::Deep, "the falls");
    // The surface slopes down along it, never up, and the bed lies under it.
    let mut previous = f32::MAX;
    for x in 10..=110 {
        let w = water(&t, x as f32, 64.0);
        assert!(
            w <= previous + 1e-4,
            "the surface rises at {x}: {w} after {previous}"
        );
        assert!(height(&t, x as f32, 64.0) < w - 0.5, "its bed at {x}");
        previous = w;
    }
    let (upper, lower) = (water(&t, 25.0, 64.0), water(&t, 85.0, 64.0));
    assert!(upper > 5.0 && upper < 5.4, "{upper}");
    assert!(lower > 1.6 && lower < 2.1, "{lower}");
    // The waterfall: the surface drops a level in two metres, white below.
    let drop = water(&t, 59.0, 64.0) - water(&t, 61.0, 64.0);
    assert!(drop > 2.5, "the falls drop {drop}");
    let side = blocks.side as usize;
    let flow = |x: f32, z: f32| {
        let (cx, cz) = blocks.column_at(x, z);
        let i = (cz as usize * side + cx as usize) * 4;
        [
            t.water_flow.0[i],
            t.water_flow.0[i + 1],
            t.water_flow.0[i + 2],
        ]
    };
    let [fx, fz, foam] = flow(30.0, 64.0);
    assert!(
        fx > 150 && fz == 128 && foam == 0,
        "it flows east: {fx}, {fz}, {foam}"
    );
    assert!(flow(62.0, 64.0)[2] > 100, "foam at the foot");
    assert_eq!(flow(20.0, 80.0), [128, 128, 0], "still off the river");
    // Taken away, the plateau and plain are back, still.
    let back = commit(&mut blocks, |b| b.curves.rivers.clear());
    assert_eq!(cell(&blocks, 20.0, 64.0), Block::ground(2));
    assert!(
        back.water_flow
            .0
            .chunks_exact(4)
            .all(|c| c[..3] == [128, 128, 0])
    );
    assert!(blocks.base.is_none());
}

/// A river no deeper than wading depth is a ford: shallow cells whose surface lies just
/// under the plain's ground, its bed a wading depth under that, so the banks meet the
/// water without a step a unit could not take.
#[test]
fn a_shallow_river_is_a_ford_its_banks_meeting_the_water() {
    let mut blocks = Blocks::flat(128);
    let course = river(
        vec![[0.0, 64.0], [60.0, 66.0], [127.0, 64.0]],
        vec![2.2, 2.1, 2.0],
        6.0,
        0.4,
    );
    let t = commit(&mut blocks, |b| b.curves.rivers = vec![course.clone()]);
    assert_eq!(cell(&blocks, 30.0, 65.0).kind, BlockKind::Shallow);
    assert_eq!(cell(&blocks, 30.0, 65.0).level, 1);
    let ground = PLAIN;
    let surface = water(&t, 30.0, 65.0);
    assert!(
        (surface - (ground - FORD_BELOW as f32)).abs() < 1e-3,
        "{surface}"
    );
    assert!((height(&t, 30.0, 65.0) - (surface - 0.4)).abs() < 1e-3);
    // Across it, no step between neighbouring vertices passes the steepest a unit
    // takes (90 cm), and the surface never stands over the bank.
    for z in 56..=74 {
        let (a, b) = (height(&t, 30.0, z as f32), height(&t, 30.0, z as f32 + 1.0));
        assert!((a - b).abs() < 0.9, "a step of {} at z {z}", (a - b).abs());
        assert!(water(&t, 30.0, z as f32) < ground + 1e-3);
    }
    // Deeper, the surface eases back to the river's own and the cells are deep.
    let deep = river(vec![[0.0, 64.0], [127.0, 64.0]], vec![2.25, 2.25], 6.0, 1.5);
    let t = commit(&mut blocks, |b| b.curves.rivers = vec![deep]);
    assert_eq!(cell(&blocks, 30.0, 64.0).kind, BlockKind::Deep);
    assert!((water(&t, 30.0, 64.0) - 2.25).abs() < 1e-3);
}

/// A waterfall is where the surface drops more than a metre within two along the
/// course: 2.95 m over 3.4 m between two points falls; 3 m over 8 m does not, and is
/// reported as a steep stretch.
#[test]
fn a_drop_within_two_metres_falls_and_a_gentler_one_is_reported() {
    let falls = |run: f32| {
        let r = river(
            vec![
                [10.0, 64.0],
                [40.0, 64.0],
                [40.0 + run, 64.0],
                [110.0, 64.0],
            ],
            vec![5.2, 5.15, 2.2, 2.1],
            6.0,
            1.2,
        );
        (r.course().iter().any(|c| c.falls), r.steep_stretches())
    };
    let (short, steep) = falls(3.4);
    assert!(short, "2.95 m over 3.4 m is a waterfall");
    assert!(steep.is_empty(), "{steep:?}");
    let (long, steep) = falls(8.0);
    assert!(!long, "3 m over 8 m is no waterfall");
    assert_eq!(steep.len(), 1, "{steep:?}");
    assert_eq!((steep[0].from, steep[0].to), (1, 2));
    assert!((steep[0].drop - 2.95).abs() < 1e-3 && (steep[0].run - 8.0).abs() < 0.2);
}

/// A hill raises the shape inside its curve, full height a falloff in from it, eased
/// out before water; removing it gives back the shape the brushes made.
#[test]
fn a_hill_raises_the_shape_and_goes_away_cleanly() {
    let mut blocks = Blocks::flat(128);
    let n = blocks.corners();
    let h = MAP_HALO as usize;
    let corner = |x: usize, z: usize| (z + h) * n + x + h;
    // A brushed bump inside where the hill will be, and a pond at its edge.
    let mut brushed = vec![0i16; n * n];
    brushed[corner(60, 60)] = 120;
    blocks.shape = Some(brushed.clone());
    let mut pond = circle("pond", 64.0, 84.0, 5.0, 6, 1);
    pond.kind = OutlineKind::Water;
    commit(&mut blocks, |b| b.outlines = vec![pond]);
    let hill = Hill {
        id: "h".into(),
        points: circle("x", 64.0, 64.0, 20.0, 8, 1).points,
        sharp: Vec::new(),
        height: 3.0,
        falloff: 6.0,
    };
    commit(&mut blocks, |b| b.curves.hills = vec![hill.clone()]);
    let shape = blocks.shape.clone().unwrap();
    assert_eq!(shape[corner(64, 64)], 300, "full height inside");
    assert_eq!(shape[corner(60, 60)], 420, "over the brushed bump");
    assert_eq!(shape[corner(64, 40)], 0, "nothing outside");
    let edge = shape[corner(64 + 18, 64)];
    assert!(edge > 0 && edge < 150, "eased in at its edge: {edge}");
    // Nothing on the pond's locked corners, eased before them.
    assert_eq!(shape[corner(64, 84)], 0);
    let near = shape[corner(64, 77)];
    assert!(near < 300, "eased before the water: {near}");
    // Gone: the brushed shape as it was.
    commit(&mut blocks, |b| b.curves.hills.clear());
    assert_eq!(blocks.shape, Some(brushed));
    // On flat ground, nothing left at all.
    let mut flat = Blocks::flat(128);
    commit(&mut flat, |b| b.curves.hills = vec![hill]);
    assert!(flat.shape.is_some());
    commit(&mut flat, |b| b.curves.hills.clear());
    assert_eq!(flat.shape, None);
}

/// A brush stroke's partial apply makes the same grids as the whole one when lakes and
/// rivers change (their own water reaches past the cells that changed).
#[test]
fn applying_what_changed_matches_the_whole_apply_with_curve_water() {
    let mut blocks = Blocks::flat(128);
    let mut pond = circle("pond", 40.0, 40.0, 10.0, 6, 1);
    pond.kind = OutlineKind::Water;
    let mut terrain = commit(&mut blocks, |b| {
        b.outlines = vec![pond];
        b.curves.lakes = vec![Lake {
            outline: "pond".into(),
            surface: 2.0,
            depth: 2.0,
        }];
    });
    for change in [
        Box::new(|b: &mut Blocks| b.curves.lakes[0].surface = 2.6) as Box<dyn Fn(&mut Blocks)>,
        Box::new(|b: &mut Blocks| {
            b.curves.rivers = vec![river(
                vec![[60.0, 20.0], [90.0, 50.0], [100.0, 110.0]],
                vec![2.5, 2.0],
                5.0,
                1.2,
            )]
        }),
        Box::new(|b: &mut Blocks| b.curves.rivers[0].surface = vec![2.6, 1.0]),
        Box::new(|b: &mut Blocks| b.curves.rivers.clear()),
    ] {
        let before = blocks.clone();
        change(&mut blocks);
        blocks.settle_outlines(&before);
        blocks.apply_changed(&before, &mut terrain);
        assert_eq!(terrain, blocks.terrain(128));
    }
}

#[test]
fn the_check_refuses_insane_curves() {
    let mut o = circle("lake", 40.0, 40.0, 8.0, 5, 1);
    o.kind = OutlineKind::Water;
    let curves = Curves {
        lakes: vec![
            Lake {
                outline: "lake".into(),
                surface: 2.0,
                depth: 0.0,
            },
            Lake {
                outline: "nothing".into(),
                surface: 2.0,
                depth: 1.0,
            },
        ],
        ramps: vec![EdgeRamp {
            outline: "lake".into(),
            along: 9.0,
            width: 2,
            length: 12,
            cut: 0,
            edges: Edges::Straight,
            direction: Direction::Out,
        }],
        rivers: vec![river(vec![[10.0, 10.0], [900.0, 10.0]], vec![], 0.5, 1.0)],
        hills: vec![Hill {
            id: "h".into(),
            points: vec![[1.0, 1.0], [2.0, 2.0]],
            sharp: Vec::new(),
            height: 9.0,
            falloff: 0.5,
        }],
    };
    let problems = check(&curves, &[o], 128);
    // Depth, no outline, off the outline, width, a point off, no surface, width,
    // too few points, height, falloff.
    assert_eq!(problems.len(), 10, "{problems:#?}");
    let text = serde_json::to_string(&curves).unwrap();
    assert_eq!(serde_json::from_str::<Curves>(&text).unwrap(), curves);
    assert!(serde_json::from_str::<Curves>(r#"{"lakes": [], "seas": []}"#).is_err());
}
