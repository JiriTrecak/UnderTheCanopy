//! Scenario tests of the generator: walls, rock kits, banks and voids against its rules.

use super::walls::contours;
use super::*;
use canopy_content::map::MAP_HALO;
use glam::{Vec2, Vec3};

/// A rock kit's walls (D193) sink the ground behind them and give it back as their tops,
/// cell by cell: on a plateau with a diagonal corner, a bay four cells wide and a ramp
/// down its side, every cell whose ground sank or a wall falls through has its top, so
/// no dent shows where the lip slabs are not drawn; and no top stands as a wall.
#[test]
fn a_rock_kits_tops_cover_all_the_ground_its_walls_sank() {
    use canopy_content::map::blocks::{Block, Cut};
    use canopy_content::map::ramp::{Edges, Fall, Ramp};
    let rock = |model: &str, top: f32| serde_json::json!({"model": model, "min": [-0.5, 0.0, -0.5], "max": [0.5, top, 0.5]});
    let recipe: BlockLook = serde_json::from_value(serde_json::json!({
        "cliff": {"albedo": "a", "tile": 4, "roughness": 0.8},
        "kit": {"rocks": {"face": [rock("face", 1.0)], "lip": [rock("lip", 0.2)], "rubble": [rock("rubble", 0.5)]},
                "rock": {"albedo": "r", "band": 6, "tile": 6, "roughness": 0.8}}
    }))
    .unwrap();
    let mut blocks = Blocks::flat(128);
    let side = blocks.side as i32;
    for z in 0..side {
        for x in 0..side {
            blocks.set(x, z, Block::ground(2));
        }
    }
    for z in 40..=83 {
        for x in 40..=83 {
            blocks.set(x, z, Block::ground(3));
        }
    }
    // A diagonal corner four cells across, a bay four cells wide, and a ramp down the
    // south side.
    for j in 0..4 {
        for i in 0..4 {
            let block = match (i + j).cmp(&3) {
                std::cmp::Ordering::Less => continue,
                std::cmp::Ordering::Equal => Block {
                    cut: Cut::SouthEast,
                    ..Block::ground(3)
                },
                std::cmp::Ordering::Greater => Block::ground(2),
            };
            blocks.set(80 + i, 80 + j, block);
        }
    }
    for z in 40..44 {
        for x in 60..64 {
            blocks.set(x, z, Block::ground(2));
        }
    }
    blocks.ramps.push(Ramp {
        x: 56 - MAP_HALO as i32,
        z: 84 - MAP_HALO as i32,
        fall: Fall::S,
        width: 8,
        length: 8,
        cut: 0,
        edges: Edges::Straight,
    });
    let mut terrain = blocks.terrain(128);
    let vertices = terrain.vertices() as usize;
    let span = vertices - 1;
    let cells = classify(&blocks, terrain.span() as usize);
    ground(&mut terrain, &cells);
    let read = |grid: &Grid| -> Vec<f32> {
        grid.0
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    };
    let stood = read(&terrain.heights);
    let shaped = shape(&mut terrain, &blocks, &cells, &recipe, None);
    let now = read(&terrain.heights);
    let halo = MAP_HALO as f32;
    let mut topped = vec![false; span * span];
    for t in shaped.caps.indices.chunks(3) {
        let p = [t[0], t[1], t[2]].map(|i| shaped.caps.vertices[i as usize].position);
        let centre = [
            (p[0][0] + p[1][0] + p[2][0]) / 3.0 + halo,
            (p[0][2] + p[1][2] + p[2][2]) / 3.0 + halo,
        ];
        topped[centre[1].floor() as usize * span + centre[0].floor() as usize] = true;
        // Never upright: a top lies as the ground did.
        let normal = (Vec3::from(p[1]) - Vec3::from(p[0]))
            .cross(Vec3::from(p[2]) - Vec3::from(p[0]))
            .normalize_or_zero();
        assert!(normal.y.abs() > 0.5, "a top stands upright at {centre:?}");
    }
    let mut sunk = 0;
    for z in 0..span {
        for x in 0..span {
            let corners =
                [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)].map(|(vx, vz)| vz * vertices + vx);
            if corners.iter().any(|&i| stood[i] - now[i] > 0.01) {
                sunk += 1;
                assert!(
                    topped[z * span + x],
                    "sunk ground with no top at ({x}, {z})"
                );
            }
        }
    }
    assert!(sunk > 100, "the walls sank the ground behind them: {sunk}");
}

/// One decision for every wall (D159): on a plateau with a hill cut into its edge (the
/// hill's two ends), a ramp down its side and a shore of deep and shallow water at its
/// foot, laid with a cliff kit, no triangle of the drawn ground stands sheer with no
/// rock before it; the ground behind the rock drops as before.
#[test]
fn no_ground_stands_sheer_with_no_rock_before_it() {
    use canopy_content::map::blocks::Block;
    let mut blocks = kit::tests::coarse();
    let side = blocks.side as i32;
    for z in 0..side {
        for x in 0..side {
            blocks.set(x, z, Block::ground(if x >= 20 { 3 } else { 1 }));
        }
    }
    // The hill: the low ground rises into the plateau, reaching in past its edge.
    for z in 6..12 {
        for x in 16..24 {
            blocks.set(
                x,
                z,
                Block {
                    kind: BlockKind::Slope,
                    ..Block::ground(1)
                },
            );
        }
    }
    // A ramp down from a ledge at level 2 beside the plateau.
    for z in 18..24 {
        for x in 14..20 {
            blocks.set(x, z, Block::ground(2));
        }
    }
    for x in [12, 13] {
        blocks.set(
            x,
            21,
            Block {
                kind: BlockKind::Ramp,
                ..Block::ground(2)
            },
        );
    }
    // A lake at the plateau's foot, deep beside the cliff, shallow beyond.
    for z in 28..36 {
        for x in 8..20 {
            let kind = if x >= 14 {
                BlockKind::Deep
            } else {
                BlockKind::Shallow
            };
            blocks.set(
                x,
                z,
                Block {
                    kind,
                    ..Block::ground(1)
                },
            );
        }
    }
    // Over the lake the plateau rises inland from its edge (sculpted, D122, as a tilted
    // mesa), its lip kept at its level by the water: the ground behind the rock stands
    // higher than the wall's top.
    let mut blocks = blocks.refined(4);
    let n = blocks.corners();
    blocks.shape = Some(
        (0..n * n)
            .map(|k| {
                let (i, j) = ((k % n) as i32, (k / n) as i32);
                if (112..=144).contains(&j) && i >= 80 {
                    ((i - 80).min(8) * 50) as i16
                } else {
                    0
                }
            })
            .collect(),
    );
    assert!(
        canopy_content::map::slope::check(&blocks).is_empty(),
        "{:?}",
        canopy_content::map::slope::check(&blocks)
    );
    let recipe = kit::tests::recipe();
    let mut terrain = blocks.terrain(128);
    let span = terrain.span() as usize;
    let cells = classify(&blocks, span);
    ground(&mut terrain, &cells);
    let before = terrain.heights.clone();
    let shaped = shape(&mut terrain, &blocks, &cells, &recipe, None);
    let vertices = terrain.vertices() as usize;
    assert!(shaped.rocks.is_some(), "the kit stands along the walls");
    let void: Vec<bool> = cells.kind.iter().map(|&k| k == BlockKind::Void).collect();
    let bare = bare_sheer(&terrain.heights, &shaped.rock, &void, vertices);
    assert!(bare.is_empty(), "sheer with no rock before it: {bare:?}");
    assert!(shaped.rock.iter().any(|&t| t > f32::NEG_INFINITY));
    assert_ne!(before, terrain.heights, "the walls' drop moved behind them");
}

/// A plateau whose edge curves round in steps of one block (D190: a stair of 1 m cells,
/// no cuts), laid with a cliff kit: rock stands along it and no triangle of the drawn
/// ground stands sheer with no rock before it.
#[test]
fn a_curved_cliff_of_one_metre_steps_stands_in_rock() {
    use canopy_content::map::blocks::Block;
    let mut blocks = Blocks::flat(128);
    let side = blocks.side as i32;
    // A quarter disc of 70 m round the map's corner, two levels up.
    for z in 0..side {
        for x in 0..side {
            let (dx, dz) = (x - 16, z - 16);
            if dx * dx + dz * dz < 70 * 70 {
                blocks.set(x, z, Block::ground(3));
            }
        }
    }
    let recipe = kit::tests::recipe();
    let mut terrain = blocks.terrain(128);
    let span = terrain.span() as usize;
    let cells = classify(&blocks, span);
    ground(&mut terrain, &cells);
    let shaped = shape(&mut terrain, &blocks, &cells, &recipe, None);
    let vertices = terrain.vertices() as usize;
    let rocks = shaped
        .rocks
        .as_ref()
        .expect("the kit stands along the walls");
    assert!(rocks.kits.iter().map(|k| k.pieces.len()).sum::<usize>() > 20);
    let void: Vec<bool> = cells.kind.iter().map(|&k| k == BlockKind::Void).collect();
    let bare = bare_sheer(&terrain.heights, &shaped.rock, &void, vertices);
    assert!(bare.is_empty(), "sheer with no rock before it: {bare:?}");
}

/// Placed ramps (D160) go through the same one decision: glued to a plateau's face,
/// cut into it, half and half, and a natural one spilling sand, each laid with a cliff
/// kit, and no triangle of their ground stands sheer with no rock before it.
#[test]
fn placed_ramps_leave_no_sheer_ground_without_rock() {
    use canopy_content::map::blocks::Block;
    use canopy_content::map::ramp::{self, Edges, Fall, Ramp};
    let mut blocks = kit::tests::coarse();
    let side = blocks.side as i32;
    for z in 0..side {
        for x in 20..side {
            blocks.set(x, z, Block::ground(2));
        }
    }
    let mut blocks = blocks.refined(4);
    // The plateau's edge at world x 64, every ramp falling west from it.
    let at = |z: i32, width: u8, length: u8, cut: u8, edges: Edges| Ramp {
        x: 64,
        z,
        fall: Fall::W,
        width,
        length,
        cut,
        edges,
    };
    for r in [
        at(18, 12, 12, 0, Edges::Straight),
        at(42, 12, 12, 12, Edges::Straight),
        at(66, 12, 16, 8, Edges::Straight),
        at(96, 8, 16, 4, Edges::Natural),
    ] {
        let fits = ramp::fit(&blocks, &r, &ramp::occupied(&blocks, None));
        assert_eq!(fits, Ok((2, 1)), "{r:?}");
        blocks.ramps.push(r);
    }
    let recipe = kit::tests::recipe();
    let mut terrain = blocks.terrain(128);
    let span = terrain.span() as usize;
    let cells = classify(&blocks, span);
    assert!(cells.kind.contains(&BlockKind::Ramp));
    assert!(
        cells.kind.contains(&BlockKind::Slope),
        "the natural one spills"
    );
    ground(&mut terrain, &cells);
    let shaped = shape(&mut terrain, &blocks, &cells, &recipe, None);
    let vertices = terrain.vertices() as usize;
    assert!(shaped.rocks.is_some(), "the kit stands along the walls");
    let void: Vec<bool> = cells.kind.iter().map(|&k| k == BlockKind::Void).collect();
    let bare = bare_sheer(&terrain.heights, &shaped.rock, &void, vertices);
    assert!(bare.is_empty(), "sheer with no rock before it: {bare:?}");
}

/// Ramps on a round plateau's edge (D191): no wall stands across a ramp's top, where
/// its ground runs back to the curve, and beside a natural one only the cliff on the
/// curve itself, none in front of it.
#[test]
fn ramps_on_a_round_outline_end_its_cliff_where_they_meet_it() {
    use canopy_content::map::curves::{Direction, EdgeRamp};
    use canopy_content::map::outline::{Outline, OutlineKind};
    use canopy_content::map::ramp::Edges;
    let mut blocks = Blocks::flat(128);
    let prior = blocks.clone();
    let points = (0..12)
        .map(|i| {
            let a = i as f32 / 12.0 * std::f32::consts::TAU;
            [50.0 + 20.0 * a.cos(), 50.0 + 20.0 * a.sin()]
        })
        .collect();
    blocks.outlines = vec![Outline {
        id: "p".into(),
        points,
        sharp: Vec::new(),
        level: 2,
        kind: OutlineKind::Ground,
        settings: Default::default(),
    }];
    let ramp = |along: f32, width: u8, edges| EdgeRamp {
        outline: "p".into(),
        along,
        width,
        length: 12,
        cut: 0,
        edges,
        direction: Direction::Out,
    };
    blocks.curves.ramps = vec![ramp(3.0, 10, Edges::Natural), ramp(9.0, 8, Edges::Straight)];
    blocks.settle_outlines(&prior);
    let terrain = blocks.terrain(128);
    let side = terrain.vertices() as usize;
    let heights = Heights {
        bytes: &terrain.heights.0,
        side,
    };
    let cells = classify(&blocks, terrain.span() as usize);
    let walls: Vec<Vec2> = contours(&heights, &heights, &cells, side, &|_| false)
        .into_iter()
        .map(|s| (s.a + s.b) * 0.5)
        .collect();
    let curve = blocks.outlines[0].curve();
    let off_curve = |w: Vec2| {
        curve
            .iter()
            .map(|c| Vec2::new(c.p[0] as f32, c.p[1] as f32).distance(w))
            .fold(f32::MAX, f32::min)
    };
    for laid in blocks.laid_ramps() {
        let f = laid.frame;
        for &w in &walls {
            let (s, t) = f.st(w.x, w.y);
            assert!(
                !(t.abs() < f.half - 1.0 && s > -f.cut - 4.0 && s < 1.0),
                "a wall across the top of {:?} at {w} (s {s}, t {t})",
                laid.ramp.edges
            );
            if laid.spread > 0.0 && t.abs() < laid.span() && s > -6.0 && s < 2.0 {
                assert!(
                    off_curve(w) < 1.2,
                    "a wall before the curve beside the natural ramp at {w} (s {s}, t {t})"
                );
            }
        }
    }
}

/// Soft banks (D196): a shallow lake's and a shallow river's drawn ground crosses the
/// water's surface on their own curves, at any angle, not where the cells end; the
/// simulation's ground is untouched.
#[test]
fn shallow_water_meets_its_banks_on_its_curve() {
    use canopy_content::map::curves::{Lake, River};
    use canopy_content::map::outline::{Outline, OutlineKind};
    let mut blocks = Blocks::flat(128);
    let prior = blocks.clone();
    let level = blocks.terrain(128);
    let ground_at = Heights {
        bytes: &level.heights.0,
        side: level.vertices() as usize,
    }
    .at(10.0, 10.0);
    let surface = ground_at - 0.34;
    let points = (0..14)
        .map(|i| {
            let a = i as f32 / 14.0 * std::f32::consts::TAU;
            let r = 18.0 + 3.0 * (3.0 * a).sin();
            [45.0 + r * a.cos(), 45.0 + 0.8 * r * a.sin()]
        })
        .collect();
    blocks.outlines = vec![Outline {
        id: "lake".into(),
        points,
        sharp: Vec::new(),
        level: 1,
        kind: OutlineKind::Water,
        settings: Default::default(),
    }];
    blocks.curves.lakes = vec![Lake {
        outline: "lake".into(),
        surface,
        depth: 0.8,
    }];
    blocks.curves.rivers = vec![River {
        id: "river".into(),
        points: vec![[90.0, 20.0], [100.0, 45.0], [88.0, 70.0], [104.0, 110.0]],
        sharp: Vec::new(),
        surface: vec![surface],
        width: vec![8.0],
        depth: vec![0.7],
    }];
    blocks.settle_outlines(&prior);
    let mut terrain = blocks.terrain(128);
    let simulated = terrain.heights.clone();
    let cells = classify(&blocks, terrain.span() as usize);
    ground(&mut terrain, &cells);
    let banks = soft_banks(&terrain, &cells, None).expect("the water has soft banks");
    assert_eq!(
        terrain.heights, simulated,
        "the simulation's ground is the cells'"
    );
    let side = terrain.vertices() as usize;
    let drawn: Vec<u8> = terrain
        .heights
        .0
        .chunks_exact(4)
        .zip(&banks)
        .flat_map(|(b, m)| (f32::from_le_bytes([b[0], b[1], b[2], b[3]]) + m).to_le_bytes())
        .collect();
    let drawn = Heights {
        bytes: &drawn,
        side,
    };
    // Along the lake's curve and the river's banks, the drawn ground passes through the
    // surface on the curve: dry a metre out, under water a metre in.
    let lake = blocks.outlines[0].curve();
    let mut shore: Vec<(Vec2, Vec2)> = (0..lake.len())
        .step_by(7)
        .map(|k| {
            let p = |k: usize| Vec2::new(lake[k].p[0] as f32, lake[k].p[1] as f32);
            let n = lake.len();
            let along = (p((k + 1) % n) - p((k + n - 1) % n)).normalize();
            let centre = Vec2::splat(45.0);
            let out = along.perp() * along.perp().dot(p(k) - centre).signum();
            (p(k), out)
        })
        .collect();
    for reach in blocks.curves.rivers[0].course().iter().step_by(9).skip(2) {
        let (p, dir) = (
            Vec2::new(reach.p[0] as f32, reach.p[1] as f32),
            Vec2::new(reach.dir[0] as f32, reach.dir[1] as f32),
        );
        let half = reach.half as f32;
        shore.push((p + dir.perp() * half, dir.perp()));
        shore.push((p - dir.perp() * half, -dir.perp()));
    }
    let mut worst = 0.0f32;
    for (p, out) in shore {
        let (dry, wet) = (p + out, p - out);
        assert!(
            drawn.at(dry.x, dry.y) > surface && drawn.at(wet.x, wet.y) < surface,
            "the waterline strays from the curve at {p}"
        );
        worst = worst.max((drawn.at(p.x, p.y) - surface).abs());
    }
    assert!(
        worst < 0.12,
        "the ground on the curve lies {worst} m off the surface"
    );
}

/// A void in a plateau: its floor sinks to the abyss's depth under the rim, and the
/// ledge's walls end a little past where the abyss swallows them.
#[test]
fn a_void_sinks_under_its_ledges_and_their_faces_end_in_the_abyss() {
    use canopy_content::map::blocks::{Block, LEVEL_HEIGHT};
    let recipe: BlockLook = serde_json::from_value(serde_json::json!({
        "cliff": {"albedo": "a", "tile": 4, "roughness": 0.8}
    }))
    .unwrap();
    let mut blocks = kit::tests::coarse();
    // Low ground (level 1), so the sunken floor lies under the dry water's height too.
    for b in &mut blocks.columns {
        *b = Block::ground(1);
    }
    for z in 14..24 {
        for x in 14..24 {
            blocks.set(
                x,
                z,
                Block {
                    kind: BlockKind::Void,
                    ..Block::default()
                },
            );
        }
    }
    let blocks = blocks.refined(4);
    let mut terrain = blocks.terrain(128);
    let side = terrain.vertices() as usize;
    let cells = classify(&blocks, terrain.span() as usize);
    abyss(&mut terrain, &blocks, &recipe);
    let heights = Heights {
        bytes: &terrain.heights.0,
        side,
    };
    let rim = LEVEL_HEIGHT;
    let a = recipe.abyss;
    assert_eq!(heights.vertex(18 * 4 + 2, 18 * 4 + 2), rim - a.depth);
    assert_eq!(
        heights.vertex(13 * 4 + 2, 18 * 4 + 2),
        rim,
        "the ledge keeps its top"
    );
    let water = Heights {
        bytes: &terrain.water_heights.0,
        side,
    };
    assert!(
        water.vertex(18 * 4 + 2, 18 * 4 + 2) < rim - a.depth,
        "no water in a void"
    );
    let (meshes, _, _, _, _, _) = cliffs(&heights, &heights, &cells, None, &recipe);
    let lowest = meshes[0]
        .vertices
        .iter()
        .map(|v| v.position[1])
        .fold(f32::MAX, f32::min);
    assert!(
        lowest > rim - a.fade - 1.6 && lowest < rim - a.fade,
        "the walls end at {lowest}"
    );
}

/// A plateau beside a slope sculpted down a level's floor (D122): the walls stand where
/// the levels drop and nowhere on the slope, and their tops follow the sculpted lip.
#[test]
fn sculpted_slopes_make_no_walls_and_cliffs_keep_their_place() {
    use canopy_content::map::blocks::Block;
    let mut blocks = kit::tests::coarse();
    for z in 0..blocks.side as i32 {
        for x in 20..blocks.side as i32 {
            blocks.set(x, z, Block::ground(2));
        }
    }
    let mut blocks = blocks.refined(4);
    let walls = |blocks: &Blocks| {
        let terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let base = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let cells = classify(blocks, terrain.span() as usize);
        let mut bytes = terrain.heights.0.clone();
        for (i, cm) in blocks.surface_offsets().iter().flatten().enumerate() {
            let h = f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
                + f32::from(*cm) / 100.0;
            bytes[i * 4..i * 4 + 4].copy_from_slice(&h.to_le_bytes());
        }
        let surface = Heights {
            bytes: &bytes,
            side,
        };
        contours(&surface, &base, &cells, side, &|_| false)
            .into_iter()
            .map(|s| ((s.a + s.b) * 0.5, s.top[0]))
            .collect::<Vec<_>>()
    };
    let flat = walls(&blocks);
    // The lower level falls 4 m over 32 cells towards the cliff (its lip at corner 80,
    // shared by top and foot), and the upper one rises back from its lip.
    let n = blocks.corners();
    blocks.shape = Some(
        (0..n * n)
            .map(|k| {
                let i = (k % n) as i32;
                if i <= 80 {
                    -((i - 48).max(0) * 25 / 2) as i16
                } else {
                    (-400 + (i - 80).min(16) * 25) as i16
                }
            })
            .collect(),
    );
    let shaped = walls(&blocks);
    assert_eq!(shaped.len(), flat.len(), "no wall on the slope");
    for ((a, _), (b, top)) in flat.iter().zip(&shaped) {
        assert_eq!(a, b, "the cliff stays where the levels drop");
        // The lip lies 4 m under its level's 6 m: the wall's top too.
        assert!((top - 2.0).abs() < 0.6, "the wall's top at {top}");
    }
}

/// A slope region (D128) where a plateau's cliff was: no wall on its cells but where
/// the cliff stands on above its flanks at its ends (D158), the cliff beyond its ends
/// where it was.
#[test]
fn a_slope_region_makes_no_walls_and_the_cliff_beside_it_stays() {
    use canopy_content::map::blocks::{Block, BlockKind};
    let mut blocks = kit::tests::coarse();
    let side = blocks.side as i32;
    for z in 0..side {
        for x in 20..side {
            blocks.set(x, z, Block::ground(2));
        }
    }
    let walls = |blocks: &Blocks| {
        let blocks = &blocks.refined(4);
        let terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let heights = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let cells = classify(blocks, terrain.span() as usize);
        contours(&heights, &heights, &cells, side, &|_| false)
            .into_iter()
            .map(|s| (s.a + s.b) * 0.5)
            .collect::<Vec<_>>()
    };
    let cliff = walls(&blocks);
    // The bank's last two columns rise into the plateau between rows 10 and 20.
    for z in 10..20 {
        for x in 18..20 {
            blocks.set(
                x,
                z,
                Block {
                    kind: BlockKind::Slope,
                    ..Block::ground(1)
                },
            );
        }
    }
    let sloped = walls(&blocks);
    let halo = MAP_HALO as f32;
    let within = |p: &Vec2| (10.0 * 4.0 - halo..20.0 * 4.0 - halo).contains(&p.y);
    assert!(cliff.iter().any(within), "a cliff stood there");
    let middle = |p: &Vec2| (11.0 * 4.0 - halo..19.0 * 4.0 - halo).contains(&p.y);
    assert!(
        !sloped.iter().any(|p| middle(p) && p.x < 20.0 * 4.0 - halo),
        "no wall on the hill"
    );
    assert!(
        sloped.iter().any(|p| within(p) && !middle(p)),
        "the cliff stands on above the hill's flanks at its ends"
    );
    let beyond = |p: &&Vec2| p.y < 9.0 * 4.0 - halo || p.y > 21.0 * 4.0 - halo;
    assert_eq!(
        cliff.iter().filter(beyond).count(),
        sloped.iter().filter(beyond).count(),
        "the cliff beyond its ends stays"
    );
}

/// The triangles of the drawn ground (two a cell, split as the terrain's mesh is) steeper
/// than 60° (the shader's backing) that show with no rock before them: in a cell no
/// wall's rock stands before, or standing higher than that rock's top (past its own
/// [`ROCK_TOP`]); a void's cells (the abyss) aside. Zero, by [`shape`].
/// How far over its wall's top the rock before a cell may reach and still count as before it
/// ([`bare_sheer`]): a rock's top stands just under the plateau, its slab's just over it.
#[cfg(test)]
const ROCK_TOP: f32 = 0.1;

#[cfg(test)]
fn bare_sheer(heights: &Grid, rock: &[f32], void: &[bool], side: usize) -> Vec<(usize, usize)> {
    let read = |x: usize, z: usize| {
        let i = (z * side + x) * 4;
        let b = &heights.0[i..i + 4];
        f32::from_le_bytes([b[0], b[1], b[2], b[3]])
    };
    let span = side - 1;
    let mut out = Vec::new();
    for z in 0..span {
        for x in 0..span {
            if void[z * span + x] {
                continue;
            }
            let p = |cx: usize, cz: usize| Vec3::new(cx as f32, read(cx, cz), cz as f32);
            let (a, b, c, d) = (p(x, z), p(x + 1, z), p(x, z + 1), p(x + 1, z + 1));
            for [u, v, w] in [[a, c, b], [b, c, d]] {
                let n = (v - u).cross(w - u);
                let top = u.y.max(v.y).max(w.y);
                if n.y.abs() < 0.5 * n.length() && top > rock[z * span + x] + ROCK_TOP + 0.05 {
                    out.push((x, z));
                }
            }
        }
    }
    out
}
