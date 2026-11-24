//! Scenario tests of the rock kits along the walls.

use super::super::cells::{Heights, classify};
use super::super::walls::{cliffs, contours, mitre, tails};
use super::rocks::{LEVEL, LIP_LIFT, SLAB_RISE};
use super::runs::{chains, run_line};
use super::*;
use canopy_content::map::blocks::{Block, BlockKind, Blocks, Cut};
use canopy_render::environment::BlockLook;
use canopy_render::terrain::rocks::{PieceModel, transform, triangles};
use glam::Vec3;
use std::collections::BTreeMap;

/// Flat level-1 ground of 4 m blocks for a 128-cell map: the scenes here are laid out a
/// block per 4 × 4 cells, then refined to the map's blocks (`Blocks::refined`).
pub(in super::super::super) fn coarse() -> Blocks {
    let side = Blocks::flat(128).side / 4;
    Blocks {
        side,
        columns: vec![Block::ground(1); (side * side) as usize],
        shape: None,
        ramps: Vec::new(),
        outlines: Vec::new(),
        curves: Default::default(),
        base: None,
    }
}

/// How tall each stand-in rock of [`recipe`] is: a box a metre across ([`model`]).
fn rock_height(name: &str) -> f32 {
    match name {
        "face" => 1.0,
        "lip" => 0.2,
        _ => 0.5,
    }
}

/// A rock kit of one face rock, one lip slab and one rubble rock.
pub(in super::super::super) fn recipe() -> BlockLook {
    let rock = |model: &str| serde_json::json!({"model": model, "min": [-0.5, 0.0, -0.5], "max": [0.5, rock_height(model), 0.5]});
    serde_json::from_value(serde_json::json!({
        "cliff": {"albedo": "a", "tile": 4, "roughness": 0.8},
        "kit": {"rocks": {"face": [rock("face")], "lip": [rock("lip")], "rubble": [rock("rubble")]},
                "rock": {"albedo": "r", "band": 6, "tile": 6, "roughness": 0.8}}
    }))
    .unwrap()
}

/// A rock's stand-in: a closed box a metre across, as tall as [`rock_height`] says.
fn model(name: &str) -> PieceModel {
    let h = rock_height(name);
    let positions: Vec<Vec3> = (0..8)
        .map(|i| {
            Vec3::new(
                if i & 1 == 0 { -0.5 } else { 0.5 },
                if i & 2 == 0 { 0.0 } else { h },
                if i & 4 == 0 { -0.5 } else { 0.5 },
            )
        })
        .collect();
    let indices = vec![
        0, 1, 3, 0, 3, 2, 4, 6, 7, 4, 7, 5, 0, 4, 5, 0, 5, 1, 2, 3, 7, 2, 7, 6, 0, 2, 6, 0, 6, 4,
        1, 5, 7, 1, 7, 3,
    ];
    PieceModel {
        normals: vec![Vec3::Y; positions.len()],
        colors: vec![Vec3::ONE; positions.len()],
        positions,
        indices,
        ..Default::default()
    }
}

/// The clean walls' triangles and the kits' layout for `blocks`.
fn walls(blocks: &Blocks) -> (usize, RockLayout) {
    let terrain = blocks.terrain(128);
    let terrain_heights = terrain.heights().unwrap();
    let side = terrain.vertices() as usize;
    let heights = Heights {
        values: &terrain_heights,
        side,
    };
    let cells = classify(blocks, terrain.span() as usize);
    let walls = cliffs(&heights, &heights, &cells, None, &recipe());
    let (meshes, rocks) = (walls.meshes, walls.rocks);
    let clean = meshes.iter().map(|m| m.indices.len() / 3).sum();
    (clean, rocks.unwrap_or_default())
}

/// A circle outline at level 2 (D191) makes a round plateau: the generator's walls run
/// round it, their tops (where the plateau's walkable ground ends) within about half a
/// metre of the curve; each wall falls in the metre beyond.
#[test]
fn a_circle_outline_walls_follow_its_curve() {
    use canopy_content::map::outline::{Outline, OutlineKind};
    let (cx, cz, r) = (63.4f32, 61.8f32, 21.0f32);
    let outline = Outline {
        id: "hill".into(),
        points: (0..10)
            .map(|i| {
                let a = i as f32 / 10.0 * std::f32::consts::TAU;
                [cx + r * a.cos(), cz + r * a.sin()]
            })
            .collect(),
        sharp: Vec::new(),
        level: 2,
        kind: OutlineKind::Ground,
        settings: Default::default(),
    };
    // The curve's distance from the middle by angle.
    let mut polar: Vec<(f32, f32)> = outline
        .curve()
        .iter()
        .map(|s| {
            let (dx, dz) = (s.p[0] as f32 - cx, s.p[1] as f32 - cz);
            (dz.atan2(dx), (dx * dx + dz * dz).sqrt())
        })
        .collect();
    polar.sort_by(|a, b| a.0.total_cmp(&b.0));
    let past = |p: Vec2| {
        let (dx, dz) = (p.x - cx, p.y - cz);
        let k = polar
            .partition_point(|q| q.0 < dz.atan2(dx))
            .min(polar.len() - 1);
        (dx * dx + dz * dz).sqrt() - polar[k].1
    };
    let mut blocks = Blocks::flat(128);
    blocks.outlines = vec![outline];
    blocks.lay_outlines();
    let terrain = blocks.terrain(128);
    let terrain_heights = terrain.heights().unwrap();
    let side = terrain.vertices() as usize;
    let heights = Heights {
        values: &terrain_heights,
        side,
    };
    let cells = classify(&blocks, terrain.span() as usize);
    let segments = contours(&heights, &heights, &cells, side, &|_| false);
    assert!(segments.len() > 60, "{} walls", segments.len());
    // Each wall's top edge, at its middle: as far behind the contour between its low
    // and high vertices as its face lies before it.
    let (low, high) = segments
        .iter()
        .map(|sg| past((sg.a + sg.b) - sg.face_at(0.5)))
        .fold((f32::MAX, f32::MIN), |(l, h), d| (l.min(d), h.max(d)));
    assert!(
        low > -0.55 && high < 0.55,
        "the walls' tops run {low} to {high} m from the curve"
    );
}

/// An outline's seed (D191) changes a rock kit's rocks along its own stretch only: an
/// outline laid where the blocks already are leaves them as they were until a stretch
/// is rerolled, and then only the rocks along it change; and a stretch without its skirt
/// has a plain wall under its lip.
#[test]
fn an_outline_reroll_changes_the_rocks_of_its_stretch_alone() {
    use canopy_content::map::outline::{Outline, OutlineKind};
    let rock = |model: &str, top: f32| serde_json::json!({"model": model, "min": [-0.5, 0.0, -0.5], "max": [0.5, top, 0.5]});
    let recipe: BlockLook = serde_json::from_value(serde_json::json!({
        "cliff": {"albedo": "a", "tile": 4, "roughness": 0.8},
        "kit": {"rocks": {"face": [rock("face-a", 1.0), rock("face-b", 1.2)],
                          "lip": [rock("lip", 0.2)], "rubble": [rock("rubble", 0.5)]},
                "rock": {"albedo": "r", "band": 6, "tile": 6, "roughness": 0.8}}
    }))
    .unwrap();
    // A square plateau 40 m across, two levels up, drawn as an outline of corners.
    let mut outline = Outline {
        id: "mesa".into(),
        points: vec![[40.0, 40.0], [80.0, 40.0], [80.0, 80.0], [40.0, 80.0]],
        sharp: vec![0, 1, 2, 3],
        level: 3,
        kind: OutlineKind::Ground,
        settings: Default::default(),
    };
    let lay = |outline: &Outline| {
        let mut blocks = Blocks::flat(128);
        blocks.outlines = vec![outline.clone()];
        blocks.lay_outlines();
        let terrain = blocks.terrain(128);
        let terrain_heights = terrain.heights().unwrap();
        let heights = Heights {
            values: &terrain_heights,
            side: terrain.vertices() as usize,
        };
        let cells = classify(&blocks, terrain.span() as usize);
        let rocks = cliffs(&heights, &heights, &cells, None, &recipe).rocks;
        let mut rocks: Vec<(String, [f32; 4], [f32; 4])> = rocks
            .unwrap_or_default()
            .kits
            .into_iter()
            .flat_map(|k| k.pieces)
            .map(|p| {
                let rows = transform(&p);
                (p.model, rows[0], rows[2])
            })
            .collect();
        rocks.sort_by(|a, b| a.1[3].total_cmp(&b.1[3]).then(a.2[3].total_cmp(&b.2[3])));
        rocks
    };
    let before = lay(&outline);
    assert!(before.len() > 80, "{} rocks", before.len());
    // The north side (z = 40, from point 0 to 1) rerolled.
    outline.reroll(0);
    let after = lay(&outline);
    let north = |r: &(String, [f32; 4], [f32; 4])| r.2[3] < 45.0;
    let (kept_before, kept_after): (Vec<_>, Vec<_>) = (
        before.iter().filter(|r| !north(r)).collect(),
        after.iter().filter(|r| !north(r)).collect(),
    );
    assert_eq!(kept_before, kept_after, "the other sides keep their rocks");
    let (was, now): (Vec<_>, Vec<_>) = (
        before.iter().filter(|r| north(r)).collect(),
        after.iter().filter(|r| north(r)).collect(),
    );
    assert!(
        !was.is_empty() && was != now,
        "the north side's rocks change"
    );
    // The north side without its skirt (D193): its wall keeps its lip slabs, with no face
    // rocks or rubble; the other sides keep theirs.
    outline.set_skirt(0, false);
    let bare = lay(&outline);
    let skirt = |r: &&(String, [f32; 4], [f32; 4])| r.0 != "lip";
    // Along its middle, clear of the corners the side walls share.
    let middle = |r: &&(String, [f32; 4], [f32; 4])| north(r) && r.1[3] > 50.0 && r.1[3] < 70.0;
    assert!(
        !bare.iter().filter(middle).any(|r| skirt(&r)),
        "no rocks on the north wall"
    );
    assert!(
        bare.iter().filter(middle).any(|r| r.0 == "lip"),
        "its lip stays"
    );
    assert_eq!(
        bare.iter().filter(|r| !north(r)).collect::<Vec<_>>(),
        kept_after,
        "the other sides keep their rocks"
    );
}

/// A rock kit (D193) lays its own rocks along every wall: face rocks, lip slabs on top and
/// rubble at the foot, the slabs' tops a little over the plateau, over the plain wall's
/// sheet straight down from its top edge.
#[test]
fn a_rock_kit_lays_face_rocks_lip_slabs_and_rubble() {
    let recipe = recipe();
    let mut blocks = Blocks::flat(128);
    plateau(&mut blocks, 40, 40, 83, 83, 3);
    let terrain = blocks.terrain(128);
    let terrain_heights = terrain.heights().unwrap();
    let side = terrain.vertices() as usize;
    let heights = Heights {
        values: &terrain_heights,
        side,
    };
    let cells = classify(&blocks, terrain.span() as usize);
    let walls = cliffs(&heights, &heights, &cells, None, &recipe);
    let (meshes, caps, steep, rocks, rocky) = (
        walls.meshes,
        walls.caps,
        walls.steep,
        walls.rocks,
        walls.rocky,
    );
    assert!(
        meshes.iter().any(|m| !m.indices.is_empty()),
        "a sheet straight down under the rocks"
    );
    assert!(
        caps.indices.is_empty(),
        "no top strip: its top is the ground's own (`ground_tops`)"
    );
    assert!(!steep.is_empty() && rocky.iter().all(|&r| r));
    let layout = rocks.expect("rocks laid");
    let count = |name: &str| {
        layout
            .kits
            .iter()
            .flat_map(|k| &k.pieces)
            .filter(|p| p.model == name)
            .count()
    };
    // The plateau's rim is about 4 × 44 m.
    assert!(
        count("face") > 120,
        "face rocks about a metre apart: {}",
        count("face")
    );
    assert!(
        count("lip") > 60,
        "lip slabs about two metres apart: {}",
        count("lip")
    );
    assert!(
        count("rubble") > 30,
        "rubble along the foot: {}",
        count("rubble")
    );
    let slabs = layout
        .kits
        .iter()
        .find(|k| k.tops == RockTops::Ground)
        .expect("slabs");
    assert!(
        slabs
            .pieces
            .iter()
            .all(|p| p.model == "lip" && p.edge.is_some())
    );
    for piece in &slabs.pieces {
        let rows = transform(piece);
        let top = piece.top;
        let highest = rows[1][3] + rows[1][1] * 0.2;
        assert!(
            (highest - (top + SLAB_RISE)).abs() < 1e-3,
            "raised past its top"
        );
        assert!(
            (top - (3.0 * LEVEL + LIP_LIFT)).abs() < 1e-3,
            "just over the plateau: {top}"
        );
    }
}

/// Plateau blocks from (x0, z0) to (x1, z1) (block columns, inclusive) at `level`.
fn plateau(blocks: &mut Blocks, x0: i32, z0: i32, x1: i32, z1: i32, level: u8) {
    for z in z0..=z1 {
        for x in x0..=x1 {
            blocks.set(x, z, Block::ground(level));
        }
    }
}

/// Every model the layouts name, as its stand-in.
fn models(layout: &RockLayout) -> BTreeMap<String, PieceModel> {
    layout
        .kits
        .iter()
        .flat_map(|k| &k.pieces)
        .map(|p| (p.model.clone(), model(&p.model)))
        .collect()
}

/// A mesa (outer corners), notched (inner corners), with a higher half (three-level
/// walls meeting two-level ones): every wall takes rock, face rocks stacked down the
/// taller drops.
#[test]
fn kits_cover_every_wall() {
    let mut blocks = coarse();
    plateau(&mut blocks, 8, 8, 15, 13, 2);
    plateau(&mut blocks, 11, 8, 12, 9, 1);
    plateau(&mut blocks, 8, 11, 11, 13, 4);
    let blocks = blocks.refined(4);
    let (segments, placed) = laid(&blocks);
    for (i, s) in segments.iter().enumerate().filter(|(_, s)| !s.tail) {
        assert!(placed.covered[i], "wall {i} at {} takes no rock", s.a);
    }
    let faces = &placed.layout.kits[0];
    assert_eq!(faces.tops, RockTops::Bare);
    // A face rock's top stands under its wall's top: on the nine-metre walls some stand
    // a row further down.
    let low = faces
        .pieces
        .iter()
        .filter(|p| p.model == "face" && p.drop > 8.0)
        .map(|p| transform(p)[1][3])
        .fold(f32::MAX, f32::min);
    assert!(low < 4.0 * LEVEL - 2.0, "rows stack down the drop: {low}");
}

/// A placed ramp (D160) standing before a cliff, glued to its face or half cut into
/// it: each of its sides takes the cliff on round it as one wall of rock, from the
/// plateau's edge to the ramp's foot, rocks standing along the side's whole length.
#[test]
fn ramps_before_a_cliff_take_its_rock_round_onto_their_sides() {
    use canopy_content::map::ramp::{self, Edges, Fall, Ramp};
    let mut blocks = coarse();
    let side = blocks.side as i32;
    // A plateau two levels up, its edge at world x 64.
    for z in 0..side {
        for x in 20..side {
            blocks.set(x, z, Block::ground(3));
        }
    }
    let mut blocks = blocks.refined(4);
    // Glued (its foot 16 cells out) and half cut in (8 out), each 12 cells wide.
    let cases = [(26, 0, 48.0), (74, 8, 56.0)];
    for (z, cut, _) in cases {
        let r = Ramp {
            x: 64,
            z,
            fall: Fall::W,
            width: 12,
            length: 16,
            cut,
            edges: Edges::Straight,
        };
        assert_eq!(
            ramp::fit(&blocks, &r, &ramp::occupied(&blocks, None)),
            Ok((3, 1))
        );
        blocks.ramps.push(r);
    }
    let (_, placed) = laid(&blocks);
    // Where the rocks stand: a stand-in's origin is its middle.
    let rocks: Vec<Vec2> = placed
        .layout
        .kits
        .iter()
        .flat_map(|k| &k.pieces)
        .map(|p| p.origin)
        .collect();
    for (z, cut, foot) in cases {
        // Each side's face, a cell outside the ramp.
        for face in [z as f32 - 7.0, z as f32 + 7.0] {
            let mut x = foot + 1.0;
            while x < 63.0 {
                let stands = rocks
                    .iter()
                    .any(|p| (p.x - x).abs() < 1.5 && (p.y - face).abs() < 3.0);
                assert!(
                    stands,
                    "ramp {z} (cut {cut}): no rock along its side at x {x}"
                );
                x += 0.5;
            }
        }
    }
}

/// A cliff meeting a slope (D128): its rocks run on into the slope's rows, sinking as
/// the drop across them gives out, instead of ending in a cut where it begins.
#[test]
fn a_cliff_dies_into_the_slope_it_meets() {
    let mut blocks = coarse();
    let side = blocks.side as i32;
    for z in 0..side {
        for x in 20..side {
            blocks.set(x, z, Block::ground(2));
        }
    }
    let halo = canopy_content::map::MAP_HALO as f32;
    let rows = 10.0 * 4.0 - halo..20.0 * 4.0 - halo;
    let reach = |layout: &RockLayout| {
        layout.kits[0]
            .pieces
            .iter()
            .map(|p| p.origin)
            .filter(|p| rows.contains(&p.y))
            .map(|p| (p.y - rows.start).min(rows.end - p.y))
            .fold(0.0f32, f32::max)
    };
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
    let blocks = blocks.refined(4);
    let (_, layout) = walls(&blocks);
    let far = reach(&layout);
    assert!(far >= 2.0, "the cliff runs {far} m into the slope");
    assert!(far <= 13.0, "the cliff runs on across the slope: {far} m");
    let sunk = tails_sunk(&blocks);
    assert!(
        sunk.iter().any(|&d| d > 0.2),
        "its rocks sink into the slope: tails sunk {sunk:?}"
    );
    let (_, again) = walls(&blocks);
    assert_eq!(layout, again, "the same blocks give the same rocks");
}

/// How far each tail's far end has sunk under the ground there (metres), with its drop
/// the same along it as at the wall it ends.
fn tails_sunk(blocks: &Blocks) -> Vec<f32> {
    let terrain = blocks.terrain(128);
    let terrain_heights = terrain.heights().unwrap();
    let side = terrain.vertices() as usize;
    let heights = Heights {
        values: &terrain_heights,
        side,
    };
    let (segments, _) = laid(blocks);
    segments
        .iter()
        .filter(|s| s.tail)
        .map(|s| {
            let drops = [0, 1].map(|e| s.top[e] - s.bottom[e]);
            assert!(
                (drops[0] - drops[1]).abs() < 1e-3,
                "a tail keeps its wall's drop: {drops:?}"
            );
            // Where the tail reads its ground: half a metre behind its line.
            [s.a, s.b]
                .iter()
                .zip(s.top)
                .map(|(&p, top)| {
                    let high = p - s.down * 0.5;
                    heights.at(high.x, high.y) - top
                })
                .fold(f32::MIN, f32::max)
        })
        .collect()
}

/// The segments as [`cliffs`] lays them (mitred, tailed, rounded) and the kit's rocks on
/// them.
fn laid(blocks: &Blocks) -> (Vec<Segment>, Placed) {
    let terrain = blocks.terrain(128);
    let terrain_heights = terrain.heights().unwrap();
    let side = terrain.vertices() as usize;
    let heights = Heights {
        values: &terrain_heights,
        side,
    };
    let cells = classify(blocks, terrain.span() as usize);
    let recipe = recipe();
    let mut segments = contours(&heights, &heights, &cells, side, &|_| true);
    mitre(&mut segments);
    let mut looks = vec![0; segments.len()];
    let stands = vec![true; segments.len()];
    tails(&mut segments, &mut looks, &stands, &heights);
    let kit_of = vec![Some(0); segments.len()];
    round(&mut segments, &kit_of);
    let placed = place(&Input {
        segments: &segments,
        kit_of,
        kits: vec![recipe.kit.as_ref().unwrap()],
        ground: None,
        stretches: &cells.stretches,
        curves: &cells.curves,
    });
    (segments, placed)
}

/// Where a ray from `origin` along `direction` (unit) meets triangle `t`.
fn hit(origin: Vec3, direction: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = direction.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-7 {
        return None;
    }
    let s = origin - t[0];
    let u = s.dot(p) / det;
    let q = s.cross(e1);
    let v = direction.dot(q) / det;
    (u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001).then(|| e2.dot(q) / det)
}

/// A mesa thirteen levels tall, its corners cut, with a notch at a floor one level
/// over the ground: the notch floor's wall ends against the mesa's on both sides
/// (a T). It faces its own low side there and lies in one line with the rest of its
/// wall, and rock stands before every wall through its whole height.
#[test]
fn tall_walls_and_the_low_walls_ending_on_them_stay_covered() {
    let mut blocks = coarse();
    plateau(&mut blocks, 6, 4, 17, 9, 14);
    plateau(&mut blocks, 11, 8, 12, 9, 2);
    for (x, z, cut) in [
        (6, 4, Cut::NorthWest),
        (17, 4, Cut::NorthEast),
        (17, 9, Cut::SouthEast),
        (6, 9, Cut::SouthWest),
        (10, 9, Cut::SouthEast),
        (13, 9, Cut::SouthWest),
    ] {
        blocks.set(
            x,
            z,
            Block {
                cut,
                ..Block::ground(14)
            },
        );
    }
    let blocks = blocks.refined(4);
    let (segments, placed) = laid(&blocks);
    let triangles: Vec<[Vec3; 3]> = placed
        .layout
        .kits
        .iter()
        .flat_map(|kit| triangles(kit, &models(&placed.layout)))
        .collect();
    // By half-metre rows of height.
    let mut rows: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for (i, t) in triangles.iter().enumerate() {
        let lo = t.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let hi = t.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        for r in (lo * 2.0).floor() as i32..=(hi * 2.0).floor() as i32 {
            rows.entry(r).or_default().push(i);
        }
    }
    let stems: Vec<&Segment> = segments.iter().filter(|s| s.stem).collect();
    assert_eq!(stems.len(), 2, "the notch's wall ends on the mesa's twice");
    for stem in stems {
        let next = segments
            .iter()
            .find(|s| !s.stem && (s.a == stem.b || s.b == stem.a) && s.top == stem.top)
            .expect("a stem carries on as its wall");
        assert!(
            stem.down.dot(next.down) > 0.9,
            "a stem faces the way its wall does: {:?} beside {:?}",
            stem.down,
            next.down
        );
    }
    // A point of another wall's face (one turned away from this one) within reach:
    // a ray there starts inside that wall's rock.
    let apart = |p: Vec2, a: Vec2, b: Vec2| {
        let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
        (p - (a + (b - a) * t)).length()
    };
    // The notch and the walls round its mouth.
    let near = |p: Vec2| p.x > 18.0 && p.x < 42.0 && p.y > 10.0 && p.y < 28.0;
    for (i, s) in segments.iter().enumerate() {
        if !near(s.a) || s.tail {
            continue;
        }
        assert!(placed.covered[i], "the kit covers wall {i}");
        for u in [0.25, 0.75] {
            let face = s.face_at(u);
            let (top, bottom) = (
                s.top[0] + (s.top[1] - s.top[0]) * u,
                s.bottom[0] + (s.bottom[1] - s.bottom[0]) * u,
            );
            let mut y = bottom + 0.4;
            while y < top - 0.6 {
                let crowded = segments.iter().any(|o| {
                    o.down.dot(s.down) < 0.5
                        && y > o.bottom[0].min(o.bottom[1])
                        && y < o.top[0].max(o.top[1])
                        && apart(face, o.face_at(0.0), o.face_at(1.0)) < 0.5
                });
                if crowded {
                    y += 0.25;
                    continue;
                }
                let origin = Vec3::new(face.x + s.down.x * 4.0, y, face.y + s.down.y * 4.0);
                let direction = Vec3::new(-s.down.x, 0.0, -s.down.y);
                let found = rows.get(&((y * 2.0).floor() as i32)).is_some_and(|row| {
                    row.iter().any(|&t| {
                        hit(origin, direction, &triangles[t])
                            .is_some_and(|d| (0.0..=5.2).contains(&d))
                    })
                });
                assert!(found, "no rock before wall {i} at {face:?}, height {y}");
                y += 0.25;
            }
        }
    }
}
/// A ramp cut half into a plateau, under a rock kit (D193): the plateau's wall turns
/// into the notch with its top level, and the ramp's side below is a wall of its own,
/// so no wall's top steps down a wall's height within a metre (which stood its slabs
/// on end).
#[test]
fn a_rock_kits_wall_keeps_its_top_into_a_half_cut_ramps_notch() {
    use canopy_content::map::ramp::{Edges, Fall, Ramp};
    let mut blocks = coarse();
    let side = blocks.side as i32;
    for z in 0..side {
        for x in 20..side {
            blocks.set(x, z, Block::ground(2));
        }
    }
    let mut blocks = blocks.refined(4);
    blocks.ramps.push(Ramp {
        x: 64,
        z: 74,
        fall: Fall::W,
        width: 8,
        length: 8,
        cut: 4,
        edges: Edges::Straight,
    });
    let segments = laid(&blocks).0;
    let kit_of = vec![Some(0); segments.len()];
    let mut notch = false;
    for (_, run, closed) in chains(&segments, &kit_of) {
        let Some(line) = run_line(&segments, &run, closed) else {
            continue;
        };
        for pair in line.nodes.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            assert!(
                (a.top - b.top).abs() <= (a.p - b.p).length() + 0.05,
                "a wall's top steps from {} to {} between {} and {}",
                a.top,
                b.top,
                a.p,
                b.p
            );
            // The plateau's wall (three metres) going on into the notch (less).
            notch |= (a.drop - 3.0).abs() < 0.05 && b.drop < 2.0 && a.top == b.top;
        }
    }
    assert!(notch, "the plateau's wall turns into the notch");
}
/// A natural ramp (D160) before a cliff: the cliff dies into its spill on either side,
/// and no wall, rock or slab runs across its head, where the ramp's own fall would
/// read as a drop.
#[test]
fn a_natural_ramps_head_stays_open() {
    use canopy_content::map::ramp::{Edges, Fall, Ramp};
    let mut blocks = coarse();
    let side = blocks.side as i32;
    for z in 0..side {
        for x in 20..side {
            blocks.set(x, z, Block::ground(2));
        }
    }
    let mut blocks = blocks.refined(4);
    // Its middle from z 70 to 78 at the cliff (x 64).
    blocks.ramps.push(Ramp {
        x: 64,
        z: 74,
        fall: Fall::W,
        width: 8,
        length: 8,
        cut: 0,
        edges: Edges::Natural,
    });
    let (segments, _) = laid(&blocks);
    let across = |p: Vec2| p.x > 58.0 && p.x < 66.0 && p.y > 70.5 && p.y < 77.5;
    for s in &segments {
        let middle = (s.a + s.b) * 0.5;
        assert!(
            !across(middle),
            "a wall crosses the ramp's head at {middle}"
        );
    }
    // The cliff on either side still runs on into the spill.
    assert!(
        segments.iter().any(|s| s.tail),
        "the cliff dies into the spill"
    );
}
