//! Place's work: where a placement lands, its ghost, and the commands that put it down.

use super::*;
use crate::document::Command;
use crate::map::Session;
use crate::map::view::step;

/// What `placing` puts down, as a ghost: its model and scale.
pub fn ghost_look(content: &canopy_content::Content, placing: &Placing) -> Option<(String, f64)> {
    match placing {
        Placing::Definition(id) => crate::map::look_of(content, id),
        Placing::Expansion => canopy_content::map::bases::fruit_kinds(content)
            .first()
            .and_then(|d| crate::map::look_of(content, d.id.as_str())),
        Placing::MainBase(_) => {
            let setup = content
                .rules
                .races
                .values()
                .filter_map(|r| r.starting_setup.as_ref())
                .next()
                .unwrap_or(&content.rules.starting_setup);
            crate::map::look_of(content, setup.hall())
        }
        Placing::Camp(_) | Placing::Scenery(_) | Placing::Camera => None,
    }
}

/// A building's centre on the 2-cell building lattice (its edges at -0.5 + 2k), for a
/// footprint `width` × `depth` cells.
pub(super) fn on_lattice(x: f64, z: f64, width: u32, depth: u32) -> (f64, f64) {
    let snap = |v: f64, size: u32| {
        let offset = f64::from(size) / 2.0 - 0.5;
        ((v - offset) / 2.0).round() * 2.0 + offset
    };
    (snap(x, width), snap(z, depth))
}

/// Where a placement lands (the simulation's rules: a building's footprint edges on the
/// 4-cell building lattice, units and resources on cell centres), and the footprint to
/// show there. Scenery and cameras land on whole metres, or anywhere when `free`.
pub struct Landing {
    pub x: f64,
    pub z: f64,
    /// Width and depth in cells, for what has a footprint.
    pub footprint: Option<(u32, u32)>,
    /// Degrees (a building's quarter turns).
    pub rotation: f64,
}

pub(super) fn landing(
    content: &canopy_content::Content,
    placing: &Placing,
    at: [f32; 2],
    free: bool,
) -> Landing {
    let (x, z) = (f64::from(at[0]), f64::from(at[1]));
    // Units and camps on a cell's centre; scenery and cameras on whole metres, or anywhere.
    let cell = |v: f64| v.round();
    let anywhere = |v: f64| if free { v } else { v.round() };
    let point = |x: f64, z: f64| Landing {
        x,
        z,
        footprint: None,
        rotation: 0.0,
    };
    let building = |d: &canopy_content::game::Definition| {
        let (w, h) = d.footprint.as_ref().map_or((2, 2), |f| (f.width, f.depth));
        let (x, z) = on_lattice(x, z, w, h);
        Landing {
            x,
            z,
            footprint: Some((w, h)),
            rotation: 0.0,
        }
    };
    match placing {
        Placing::Definition(id) => match content.definition(id) {
            Some(d) if d.kind == canopy_content::game::Kind::Building => building(d),
            _ => point(cell(x), cell(z)),
        },
        Placing::MainBase(_) | Placing::Expansion => {
            let (x, z) = canopy_content::map::bases::snap(x, z);
            let setup = content
                .rules
                .races
                .values()
                .filter_map(|r| r.starting_setup.as_ref())
                .next()
                .unwrap_or(&content.rules.starting_setup);
            Landing {
                x,
                z,
                footprint: content
                    .definition(setup.hall())
                    .and_then(|d| d.footprint.as_ref())
                    .map(|f| (f.width, f.depth)),
                rotation: 0.0,
            }
        }
        Placing::Camp(_) => point(cell(x), cell(z)),
        Placing::Scenery(_) | Placing::Camera => point(anywhere(x), anywhere(z)),
    }
}

/// The base Place of `placing` puts with its hall spot at (`x`, `z`) (D167): the
/// session's turn and fruit kind, the biome's first base decal.
pub(super) fn base_of_placing(
    session: &Session,
    content: &canopy_content::Content,
    placing: &Placing,
    x: f64,
    z: f64,
) -> Result<canopy_content::map::bases::Base, String> {
    use canopy_content::map::bases::BaseKind;
    let map = session.map.as_ref().ok_or("the map is not loaded")?;
    let (kind, player) = match placing {
        Placing::MainBase(n) => (BaseKind::Main, Some(*n)),
        _ => (BaseKind::Expansion, None),
    };
    let sets = detail::sets(session)
        .map(|s| s.light.biome.details.clone())
        .unwrap_or_default();
    bases::build(
        map,
        content,
        &bases::Spec {
            kind,
            player,
            x,
            z,
            turn: session.tools.turn,
            fruit: session.tools.fruit.clone(),
            nectar: None,
            decal: None,
        },
        &sets,
    )
}

/// Places what Place puts down at `at`, owned by player `owner` (0: no one) when it can
/// be: a unit or building, a camp, a player's start (moved when it is there already), one
/// amber node, or a piece of scenery. In blocks nothing needs a pad: the blocks are the
/// ground.
pub(super) fn place(
    session: &mut Session,
    content: &canopy_content::Content,
    docs: &crate::map::view::Docs,
    placing: &Placing,
    owner: u8,
    at: [f32; 2],
) -> Option<crate::tabs::Edit> {
    use crate::map::tools::Placement;
    use serde_json::json;
    let land = landing(content, placing, at, session.blocks.free);
    let (x, z) = (land.x, land.z);
    session.map.as_ref()?;
    let map_doc = session.path("map.json");
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    let entities = list(&docs.map["entities"]);
    let fresh = |prefix: &str, taken: Vec<String>| {
        let n = (1..)
            .find(|n| !taken.iter().any(|t| t == &format!("{prefix}{n}")))
            .unwrap_or(1);
        format!("{prefix}{n}")
    };
    let entity_ids: Vec<String> = entities
        .iter()
        .filter_map(|e| e["id"].as_str().map(str::to_string))
        .collect();
    let insert_entity = |value: serde_json::Value| Command::Insert {
        document: map_doc.clone(),
        pointer: "/entities".into(),
        index: entities.len(),
        value,
    };
    match placing {
        Placing::Camera => match cameras::place(session, docs, x, z) {
            Ok(edit) => Some(edit),
            Err(why) => {
                session.error = Some(why);
                None
            }
        },
        Placing::Camp(camp) => {
            session.tools.tier = camp.tier;
            session.tools.camp = Some(camp.clone());
            let mut edit = crate::map::view::place(session, content, docs, Placement::Camp, x, z)
                .ok()
                .flatten()?;
            edit.commands.retain(
                |c| !matches!(c, Command::Patch { document, .. } if document.ends_with("heights.grid")),
            );
            Some(edit)
        }
        Placing::MainBase(_) | Placing::Expansion => {
            let base = match base_of_placing(session, content, placing, x, z) {
                Ok(base) => base,
                Err(why) => {
                    session.error = Some(why);
                    return None;
                }
            };
            let label = match base.player {
                Some(p) => format!("Place main base P{p}"),
                None => "Place an expansion".into(),
            };
            Some(bases::put(session, docs, &base, &label))
        }
        Placing::Definition(id) => {
            let definition = content.definition(id)?;
            let neutral = session
                .blocks
                .catalog
                .find(placing)
                .is_none_or(|e| e.neutral);
            let owner = if neutral || owner == 0 {
                "none".to_string()
            } else {
                format!("player.{owner}")
            };
            let building = definition.kind == canopy_content::game::Kind::Building;
            let short = id.rsplit('.').next().unwrap_or(id);
            let mut entity = json!({
                "definition": id,
                "id": fresh(&format!("{short}."), entity_ids),
                "owner": owner,
                "position": {"x": x, "y": z},
                "rotation": 0.0,
            });
            if building {
                entity["initialState"] = json!({"construction": "complete"});
            }
            Some(step(
                session,
                &format!("Place {}", definition.name),
                vec![insert_entity(entity)],
            ))
        }
        Placing::Scenery(id) => {
            let objects = list(&docs.scenery["objects"]);
            let short = id.rsplit('.').next().unwrap_or(id);
            let taken = objects
                .iter()
                .filter_map(|o| o["id"].as_str().map(str::to_string))
                .collect();
            // A turn picked by the place, so a row of the same piece does not repeat.
            let yaw = ((x * 12.9898 + z * 78.233).sin() * 43758.545).fract().abs()
                * std::f64::consts::TAU;
            let object = json!({
                "id": fresh(&format!("{short}."), taken),
                "asset": id,
                "x": x,
                "z": z,
                "yaw": yaw,
            });
            Some(step(
                session,
                "Place scenery",
                vec![Command::Insert {
                    document: session.path("scenery.json"),
                    pointer: "/objects".into(),
                    index: objects.len(),
                    value: object,
                }],
            ))
        }
    }
}
