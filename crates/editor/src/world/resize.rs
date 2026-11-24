//! Resizing a map: a new playable area and border, everything on the old playable area
//! keeping its place on it. One operation for the Map panel and MCP; it builds commands
//! only and knows nothing of egui.

use crate::document::{Command, Sample};
use crate::map::Session;
use crate::map::view::{Docs, step};
use crate::tabs::Edit;
use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{Block, BlockKind, Blocks};
use canopy_content::map::package::{
    BLOCKS_BASE_FILE, CURVES_FILE, DETAILS_FILE, MAP_FILE, OUTLINES_FILE, PATCHES_FILE, RAMPS_FILE,
    SCENERY_FILE,
};
use canopy_content::map::paint::{PAINT_PER_CELL, Paint};
use serde_json::{Value, json};

/// Cells a map's playable size and its place in the map step by: four, so the building
/// lattice and every grid keep their places when it grows or shrinks.
pub const SIZE_STEP: u32 = 4;

/// Cells across in all for playable `width` × `height` with `border` round it: the next
/// multiple of 32, or none past the largest map.
pub fn total_size([width, height, border]: [u32; 3]) -> Option<u32> {
    let total = (width.max(height) + 2 * border).div_ceil(32) * 32;
    canopy_content::map::valid_size(total.max(128)).then_some(total.max(128))
}

/// The step that gives the map a playable area of `width` × `height` (multiples of
/// [`SIZE_STEP`]) with `border` round it: the map grows or shrinks round its playable
/// area, keeping its blocks and everything on them where they stand on the old playable
/// area (new ground inside, forest in the border). What falls off the map goes, except
/// what scripts name (a mission's regions and cameras), which keeps to the map's edge.
pub fn resize(
    session: &Session,
    docs: &Docs,
    [width, height, border]: [u32; 3],
) -> Result<Edit, String> {
    let map = session.map.as_ref().ok_or("the map is not loaded")?;
    if width % SIZE_STEP != 0 || height % SIZE_STEP != 0 {
        return Err(format!("the playable size steps by {SIZE_STEP} cells"));
    }
    let old = Blocks::of(&map.authoring.terrain)
        .ok_or("the map has no blocks")?
        .map_err(|e| e.to_string())?;
    let total = total_size([width, height, border]).ok_or_else(|| {
        format!(
            "Too large: a map is at most {} cells across",
            canopy_content::map::MAX_MAP_SIZE
        )
    })?;
    let snap = |v: u32| v - v % SIZE_STEP;
    let (x, z) = (snap((total - width) / 2), snap((total - height) / 2));
    let area = map.playable_area();
    // How far everything moves (whole steps, so the building lattice holds).
    let shift = Shift {
        dx: i64::from(x) - i64::from(area.x),
        dz: i64::from(z) - i64::from(area.z),
        total,
    };
    let blocks = moved_blocks(&old, shift, [x, z, width, height]);
    let terrain = blocks.terrain(total);
    let (span, vertices) = (terrain.span(), terrain.vertices());
    let map_doc = session.path(MAP_FILE);
    let set = |document: &str, pointer: &str, value: Value| Command::Set {
        document: document.to_string(),
        pointer: pointer.into(),
        value,
        at: None,
    };
    let entities = shift.list(&docs.map["entities"], &|e| {
        let (px, pz) = shift.point(num(&e["position"]["x"]), num(&e["position"]["y"]))?;
        let mut e = e.clone();
        e["position"] = json!({"x": px, "y": pz});
        Some(e)
    });
    let kept: Vec<&str> = entities
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["id"].as_str())
        .collect();
    let at_xz = |v: &Value| {
        let (px, pz) = shift.point(num(&v["x"]), num(&v["z"]))?;
        let mut v = v.clone();
        v["x"] = json!(px);
        v["z"] = json!(pz);
        Some(v)
    };
    let camps = shift.list(&docs.map["camps"], &|c| {
        let members: Vec<Value> = c["members"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m.as_str().is_some_and(|m| kept.contains(&m)))
            .cloned()
            .collect();
        (!members.is_empty()).then(|| {
            let mut c = c.clone();
            c["members"] = Value::Array(members);
            c["home"] = json!({
                "x": num(&c["home"]["x"]) + shift.dx as f64,
                "y": num(&c["home"]["y"]) + shift.dz as f64,
            });
            c
        })
    });
    let grid = |file: &str, element: Sample, side: u32, bytes: &[u8]| Command::Grid {
        document: session.path(&format!("terrain/{file}.grid")),
        element,
        width: side,
        height: side,
        bytes: bytes.to_vec(),
    };
    let mut commands = vec![
        set(&map_doc, "/size", json!(total)),
        set(
            &map_doc,
            "/playable",
            json!({"x": x, "z": z, "width": width, "height": height}),
        ),
        set(&map_doc, "/entities", entities.clone()),
        set(
            &map_doc,
            "/playerStarts",
            shift.list(&docs.map["playerStarts"], &at_xz),
        ),
        set(&map_doc, "/camps", camps),
        set(
            &session.path(SCENERY_FILE),
            "/objects",
            shift.list(&docs.scenery["objects"], &at_xz),
        ),
        // Bases (D167) move with the ground; one whose hall spot leaves the map goes.
        set(&map_doc, "/bases", shift.list(&docs.map["bases"], &at_xz)),
        grid("heights", Sample::F32, vertices, &terrain.heights.0),
        grid(
            "water-heights",
            Sample::F32,
            vertices,
            &terrain.water_heights.0,
        ),
        grid("water-flow", Sample::Rgba8, span, &terrain.water_flow.0),
    ];
    commands.extend(mission_commands(&map_doc, &docs.map["mission"], shift));
    if let Some(blocks) = &terrain.blocks {
        commands.push(grid("blocks", Sample::Rgba8, span, &blocks.0));
    }
    if let Some(blocked) = &terrain.blocked {
        commands.push(grid("blocked", Sample::U8, span, &blocked.0));
    }
    if old.shape.is_some() {
        let document = session.path("terrain/shape.grid");
        commands.push(match &terrain.shape {
            Some(shape) => {
                let n = canopy_content::map::shape::corners(total) as u32;
                Command::Grid {
                    document,
                    element: Sample::I16,
                    width: n,
                    height: n,
                    bytes: shape.0.clone(),
                }
            }
            None => Command::Delete { document },
        });
    }
    let whole = |file: &str, had: bool, empty: bool, pointer: &str, value: Value| {
        let document = session.path(file);
        had.then(|| match empty {
            true => Command::Delete { document },
            false => set(&document, pointer, value),
        })
    };
    commands.extend(whole(
        CURVES_FILE,
        !old.curves.is_empty(),
        terrain.curves.is_empty(),
        "",
        serde_json::to_value(&terrain.curves).map_err(|e| e.to_string())?,
    ));
    commands.extend(whole(
        RAMPS_FILE,
        !old.ramps.is_empty(),
        terrain.ramps.is_empty(),
        "/ramps",
        json!(terrain.ramps),
    ));
    commands.extend(whole(
        OUTLINES_FILE,
        !old.outlines.is_empty(),
        terrain.outlines.is_empty(),
        "/outlines",
        json!(terrain.outlines),
    ));
    if old.has_layers() {
        let base = session.path(BLOCKS_BASE_FILE);
        commands.push(match &terrain.blocks_base {
            Some(grid) => Command::Grid {
                document: base,
                element: Sample::Rgba8,
                width: span,
                height: span,
                bytes: grid.0.clone(),
            },
            None => Command::Delete { document: base },
        });
    }
    // The painted ground (D188) moves with it, whole cells.
    let old_terrain = &map.authoring.terrain;
    if let Some(weights) = &old_terrain.weights {
        let paint = Paint::decode(weights, old_terrain.size)?;
        let document = session.path("terrain/paint.grid");
        let moved = shift.paint(&paint).encode();
        commands.push(match moved.0.is_empty() {
            true => Command::Delete { document },
            false => {
                let side = canopy_content::map::paint::side(total);
                Command::Grid {
                    document,
                    element: Sample::U8,
                    width: side as u32,
                    height: (moved.0.len() / side) as u32,
                    bytes: moved.0,
                }
            }
        });
    }
    // Ground details (D133) move with the ground; those off the map go.
    if docs.details {
        let details: Vec<_> = map
            .authoring
            .details
            .iter()
            .filter_map(|d| {
                let (x, z) = shift.point(d.x, d.z)?;
                Some(canopy_content::map::Detail { x, z, ..d.clone() })
            })
            .collect();
        commands.push(set(
            &session.path(DETAILS_FILE),
            "/details",
            serde_json::to_value(details).map_err(|e| e.to_string())?,
        ));
    }
    // Patches (D169) all stay, for the pieces they made name them: their outlines and
    // the paint they own move with the ground.
    if docs.patches {
        let side = canopy_content::map::paint::side(total) as i32;
        let patches: Vec<_> = map
            .authoring
            .patches
            .iter()
            .map(|p| canopy_content::map::patch::Patch {
                outline: p
                    .outline
                    .iter()
                    .map(|ring| {
                        ring.iter()
                            .map(|q| [q[0] + shift.dx as f64, q[1] + shift.dz as f64])
                            .collect()
                    })
                    .collect(),
                painted: shift.runs(&p.painted, side),
                ..p.clone()
            })
            .collect();
        commands.push(set(
            &session.path(PATCHES_FILE),
            "/patches",
            serde_json::to_value(patches).map_err(|e| e.to_string())?,
        ));
    }
    let mut edit = step(session, "Map size", commands);
    edit.merge = None;
    Ok(edit)
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// How far a resize moves everything, in whole cells, onto a map `total` cells across.
#[derive(Debug, Clone, Copy)]
struct Shift {
    dx: i64,
    dz: i64,
    total: u32,
}

impl Shift {
    /// World point (`x`, `z`) moved, when it is still on the map.
    fn point(self, x: f64, z: f64) -> Option<(f64, f64)> {
        let (x, z) = (x + self.dx as f64, z + self.dz as f64);
        let edge = f64::from(self.total);
        (x >= 0.0 && z >= 0.0 && x < edge && z < edge).then_some((x, z))
    }

    /// A JSON list, each entry moved by `f` (none: it goes).
    fn list(self, list: &Value, f: &dyn Fn(&Value) -> Option<Value>) -> Value {
        Value::Array(
            list.as_array()
                .into_iter()
                .flatten()
                .filter_map(f)
                .collect(),
        )
    }

    /// The painted weights on the new map, whole cells moved.
    fn paint(self, old: &Paint) -> Paint {
        let side = canopy_content::map::paint::side(self.total);
        let (di, dj) = (
            self.dx * i64::from(PAINT_PER_CELL),
            self.dz * i64::from(PAINT_PER_CELL),
        );
        let n = old.side as i64;
        let layers = old
            .layers
            .iter()
            .map(|layer| {
                let mut moved = vec![0u8; side * side];
                for j in 0..side as i64 {
                    for i in 0..side as i64 {
                        let (oi, oj) = (i - di, j - dj);
                        if (0..n).contains(&oi) && (0..n).contains(&oj) {
                            moved[(j * side as i64 + i) as usize] = layer[(oj * n + oi) as usize];
                        }
                    }
                }
                moved
            })
            .collect();
        Paint { side, layers }
    }

    /// A patch's painted runs (`[z, x, length, value]` in paint samples from the halo's
    /// corner) moved, cut to a grid `side` samples across.
    fn runs(self, runs: &[[i32; 4]], side: i32) -> Vec<[i32; 4]> {
        let per = PAINT_PER_CELL as i32;
        let halo = (MAP_HALO * PAINT_PER_CELL) as i32;
        let (lo, hi) = (-halo, side - halo);
        runs.iter()
            .filter_map(|&[j, i, length, value]| {
                let (j, i) = (j + self.dz as i32 * per, i + self.dx as i32 * per);
                let (start, end) = (i.max(lo), (i + length).min(hi));
                ((lo..hi).contains(&j) && start < end).then_some([j, start, end - start, value])
            })
            .collect()
    }
}

/// The blocks moved onto the new map: the old ones where they land, new ground inside the
/// playable area `[x, z, width, height]` and forest in the border; ramps, outlines and
/// curves with them (those left off the map go) and the sculpted shape.
fn moved_blocks(old: &Blocks, shift: Shift, [x, z, width, height]: [u32; 4]) -> Blocks {
    let Shift { dx, dz, total } = shift;
    let mut blocks = Blocks::flat(total);
    let side = blocks.side as i32;
    let halo = MAP_HALO as i32;
    let (cx, cz) = (dx as i32, dz as i32);
    // The base layer under the outlines (D191) moves; the outlines are laid on it again.
    let mut under = old.clone();
    if let Some(base) = old.base.clone().filter(|b| b.len() == old.columns.len()) {
        under.columns = base;
    }
    for column_z in 0..side {
        for column_x in 0..side {
            let block = under.get(column_x - cx, column_z - cz).unwrap_or_else(|| {
                let (wx, wz) = (column_x - halo, column_z - halo);
                let inside = wx >= x as i32
                    && wz >= z as i32
                    && wx < (x + width) as i32
                    && wz < (z + height) as i32;
                let mut block = Block::ground(1);
                if !inside {
                    block.kind = BlockKind::Wall;
                }
                block
            });
            blocks.set(column_x, column_z, block);
        }
    }
    blocks.ramps = old
        .ramps
        .iter()
        .map(|r| canopy_content::map::ramp::Ramp {
            x: r.x + cx,
            z: r.z + cz,
            ..*r
        })
        .filter(|r| r.x >= 0 && r.z >= 0 && r.x <= total as i32 && r.z <= total as i32)
        .collect();
    let reach = (-(MAP_HALO as f32))..=(total + MAP_HALO) as f32;
    let moved = |points: &[[f32; 2]]| -> Option<Vec<[f32; 2]>> {
        let points: Vec<[f32; 2]> = points
            .iter()
            .map(|p| [p[0] + dx as f32, p[1] + dz as f32])
            .collect();
        points
            .iter()
            .flatten()
            .all(|v| reach.contains(v))
            .then_some(points)
    };
    blocks.outlines = old
        .outlines
        .iter()
        .filter_map(|o| {
            Some(canopy_content::map::outline::Outline {
                points: moved(&o.points)?,
                ..o.clone()
            })
        })
        .collect();
    // Lakes and ramps on outlines go with them (keyed by the outline, along its curve).
    blocks.curves = old.curves.clone();
    blocks.curves.rivers = old
        .curves
        .rivers
        .iter()
        .filter_map(|r| {
            Some(canopy_content::map::curves::River {
                points: moved(&r.points)?,
                ..r.clone()
            })
        })
        .collect();
    blocks.curves.hills = old
        .curves
        .hills
        .iter()
        .filter_map(|h| {
            Some(canopy_content::map::curves::Hill {
                points: moved(&h.points)?,
                ..h.clone()
            })
        })
        .collect();
    blocks.curves.prune(&blocks.outlines);
    // The sculpted ground (D122) moves with it, a corner a cell (the hills' part with it).
    if let Some(shape) = &old.shape {
        let (n_old, n_new) = (old.corners() as i64, blocks.corners() as i64);
        let mut moved = vec![0i16; (n_new * n_new) as usize];
        for j in 0..n_new {
            for i in 0..n_new {
                let (oi, oj) = (i - dx, j - dz);
                if (0..n_old).contains(&oi) && (0..n_old).contains(&oj) {
                    moved[(j * n_new + i) as usize] = shape[(oj * n_old + oi) as usize];
                }
            }
        }
        blocks.shape = moved.iter().any(|&v| v != 0).then_some(moved);
    }
    blocks.lay_outlines();
    blocks
}

/// A mission's regions and cameras moved with the ground. Scripts name them, so one that
/// would leave the map keeps to its edge instead of going.
fn mission_commands(map_doc: &str, mission: &Value, shift: Shift) -> Vec<Command> {
    let edge = f64::from(shift.total);
    let mut commands = Vec::new();
    for (list, whole) in [("regions", true), ("cameras", false)] {
        let Some(entries) = mission[list].as_array() else {
            continue;
        };
        let moved = entries
            .iter()
            .map(|entry| {
                let mut entry = entry.clone();
                for (axis, by) in [("x", shift.dx), ("y", shift.dz)] {
                    let v = (num(&entry[axis]) + by as f64).clamp(0.0, edge);
                    // Regions stand on whole cells, cameras anywhere.
                    entry[axis] = match whole {
                        true => json!((v as u32).min(shift.total.saturating_sub(1))),
                        false => json!(v),
                    };
                }
                entry
            })
            .collect();
        commands.push(Command::Set {
            document: map_doc.to_string(),
            pointer: format!("/mission/{list}"),
            value: Value::Array(moved),
            at: None,
        });
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::map::grid::Grid;

    /// A flat 128-cell map with one of everything a resize must carry: painted ground, a
    /// detail, a patch owning paint, a scenery piece, a start, a mission region and camera.
    fn dressed() -> (Session, Docs) {
        let mut map: canopy_content::map::UtcMap = serde_json::from_value(json!({
            "name": "Test",
            "size": 128,
            "playerStarts": [],
            "entities": [],
            "camps": [],
            "authoring": {"objects": [], "terrain": {
                "size": 128, "heights": "", "waterHeights": "", "waterFlow": "",
                "paint": []
            }}
        }))
        .expect("a test map");
        map.authoring.terrain = Blocks::flat(128).terrain(128);
        let mut paint = Paint::empty(128, 1);
        let at = |x: u32, z: u32| {
            let (i, j) = (
                (x + MAP_HALO) * PAINT_PER_CELL,
                (z + MAP_HALO) * PAINT_PER_CELL,
            );
            (j as usize) * paint.side + i as usize
        };
        let sample = at(40, 50);
        paint.layers[0][sample] = 200;
        map.authoring.terrain.weights = Some(Grid(paint.layers.concat()));
        map.authoring.details = vec![canopy_content::map::Detail {
            set: "stones".into(),
            piece: "a".into(),
            x: 40.5,
            z: 50.5,
            yaw: 0.0,
            size: 1.0,
            patch: None,
        }];
        // Runs are [z, x, length, value] in paint samples from world 0.
        let run = |x: i32, z: i32| [z * 2, x * 2, 4, 7];
        map.authoring.patches = vec![canopy_content::map::patch::Patch {
            id: "patch-1".into(),
            recipe: "patch.test".into(),
            seed: 1,
            density: 1.0,
            outline: vec![vec![[30.0, 30.0], [50.0, 30.0], [40.0, 45.0]]],
            painted: vec![run(40, 50)],
        }];
        let docs = Docs {
            map: json!({
                "entities": [],
                "playerStarts": [{"player": 1, "x": 20.0, "z": 24.0}],
                "camps": [],
                "bases": [],
                "mission": {
                    "regions": [{"id": "gate", "x": 60, "y": 64, "radius": 4.0}],
                    "cameras": [{"id": "intro", "x": 60.5, "y": 64.0, "distance": 100.0,
                        "pitch": 56.0, "yaw": 0.0, "fov": 34.3}],
                }
            }),
            scenery: json!({"objects": [{"id": "a", "asset": "x", "x": 10.0, "z": 12.0}]}),
            package: json!({}),
            details: true,
            patches: true,
            script: None,
        };
        let mut session = Session::new("maps/test/flat.utcm");
        session.map = Some(map);
        (session, docs)
    }

    fn value<'a>(edit: &'a Edit, file: &str, at: &str) -> &'a Value {
        edit.commands
            .iter()
            .find_map(|c| match c {
                Command::Set {
                    document,
                    pointer,
                    value,
                    ..
                } if document.ends_with(file) && pointer == at => Some(value),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no {file}{at}"))
    }

    /// Growing a map's border moves everything on it with its playable area: placements,
    /// scenery, the painted ground, details, patches (outline and owned paint) and the
    /// mission's regions and cameras all keep their place on the playable area.
    #[test]
    fn a_resize_keeps_everything_on_the_playable_area() {
        let (session, docs) = dressed();
        // 128 playable with 32 round it: 192 across, the playable area at 32.
        let edit = resize(&session, &docs, [128, 128, 32]).expect("a resize");
        let d = 32.0;
        assert_eq!(value(&edit, "map.json", "/size"), &json!(192));
        let start = &value(&edit, "map.json", "/playerStarts")[0];
        assert_eq!(
            (start["x"].as_f64(), start["z"].as_f64()),
            (Some(20.0 + d), Some(24.0 + d))
        );
        let object = &value(&edit, "scenery.json", "/objects")[0];
        assert_eq!(object["x"].as_f64(), Some(10.0 + d));
        let detail = &value(&edit, "details.json", "/details")[0];
        assert_eq!(
            (detail["x"].as_f64(), detail["z"].as_f64()),
            (Some(40.5 + d), Some(50.5 + d))
        );
        let patch = &value(&edit, "patches.json", "/patches")[0];
        assert_eq!(patch["outline"][0][0], json!([30.0 + d, 30.0 + d]));
        assert_eq!(
            patch["painted"][0],
            json!([(50 + 32) * 2, (40 + 32) * 2, 4, 7])
        );
        let mission = |list: &str| value(&edit, "map.json", &format!("/mission/{list}"))[0].clone();
        assert_eq!(
            (
                mission("regions")["x"].clone(),
                mission("regions")["y"].clone()
            ),
            (json!(92), json!(96))
        );
        assert_eq!(mission("cameras")["x"].as_f64(), Some(60.5 + d));
        // The painted sample lies under the same cell of the playable area.
        let grid = edit
            .commands
            .iter()
            .find_map(|c| match c {
                Command::Grid {
                    document, bytes, ..
                } if document.ends_with("paint.grid") => Some(Grid(bytes.clone())),
                _ => None,
            })
            .expect("the paint grid");
        let paint = Paint::decode(&grid, 192).expect("a whole grid");
        let (i, j) = (
            (40 + 32 + MAP_HALO) * PAINT_PER_CELL,
            (50 + 32 + MAP_HALO) * PAINT_PER_CELL,
        );
        assert_eq!(paint.layers[0][j as usize * paint.side + i as usize], 200);
        assert_eq!(paint.layers[0].iter().filter(|&&v| v != 0).count(), 1);
    }
}
