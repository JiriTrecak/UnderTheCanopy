//! Place's work: where a placement lands, its ghost, and the commands that put it down.

use super::frame::{Frame, Pass};
use super::*;
use crate::document::Command;
use crate::map::Session;
use crate::map::view::step;
use egui::Color32;
use glam::Vec3;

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
    use serde_json::json;
    let land = landing(content, placing, at, session.blocks.tools.free);
    let (x, z) = (land.x, land.z);
    session.map.as_ref()?;
    let map_doc = session.path(canopy_content::map::package::MAP_FILE);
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
            crate::map::view::place_camp(session, content, docs, x, z).ok()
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
                .pickers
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
                    document: session.path(canopy_content::map::package::SCENERY_FILE),
                    pointer: "/objects".into(),
                    index: objects.len(),
                    value: object,
                }],
            ))
        }
    }
}

/// Place: shows where a click lands and what it puts down (its ghost), red with the
/// reason where it may not stand; Q and E turn a base being placed.
pub(super) struct Hooks;

impl Tool for Hooks {
    fn keys(&self, session: &mut Session, input: &egui::InputState, _pass: &mut Pass) {
        // Q and E turn a base being placed by an eighth (D167).
        if !matches!(
            session.blocks.tools.placing,
            Placing::MainBase(_) | Placing::Expansion
        ) {
            return;
        }
        for (key, sign) in [(egui::Key::Q, -1), (egui::Key::E, 1)] {
            if input.key_pressed(key) {
                let now = session
                    .tools
                    .turn
                    .or(session.tools.shown)
                    .unwrap_or(canopy_content::map::bases::Turn::S);
                session.tools.turn = Some(now.turned(sign));
            }
        }
    }

    fn hover(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        _area: &Area,
        _c: (i32, i32),
        p: Vec3,
    ) {
        let Some(map) = session.map.as_ref() else {
            return;
        };
        let gold = Color32::from_rgb(255, 214, 120);
        let red = Color32::from_rgb(240, 90, 80);
        let Some(content) = f.content else {
            f.ring(map, p, 4.0, gold);
            return;
        };
        let state = &session.blocks;
        let land = landing(content, &state.tools.placing, [p.x, p.z], state.tools.free);
        // A base shows whole (D167): hall spot, fruit, gnaw spots, decal.
        let base_ghost = match &state.tools.placing {
            Placing::MainBase(_) | Placing::Expansion => {
                base_of_placing(session, content, &state.tools.placing, land.x, land.z).ok()
            }
            _ => None,
        };
        let why = match &base_ghost {
            Some(base) => f
                .terrain
                .and_then(|t| bases::problem(map, content, t, base)),
            None => f
                .terrain
                .and_then(|t| problem(map, content, t, &state.tools.placing, &land, &[])),
        };
        let color = if why.is_some() { red } else { gold };
        let (x, z) = (land.x as f32, land.z as f32);
        pass.shown_turn = base_ghost.as_ref().map(|b| b.turn);
        match (&base_ghost, land.footprint) {
            (Some(base), _) => {
                let to_screen = |q: Vec3| f.project(q);
                let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
                bases::draw(&f.painter, &to_screen, &ground, content, base, color);
            }
            (None, Some((w, h))) => f.ground_rect(map, x, z, w as f32, h as f32, color),
            (None, None) => {
                let y = crate::map::tools::ground_at(map, x, z);
                f.ring(map, Vec3::new(x, y, z), 1.2, color);
            }
        }
        let owner = match &state.tools.placing {
            Placing::MainBase(n) => Some(usize::from(n.saturating_sub(1))),
            Placing::Definition(_)
                if state.tools.owner > 0
                    && state
                        .pickers
                        .catalog
                        .find(&state.tools.placing)
                        .is_some_and(|e| !e.neutral) =>
            {
                Some(usize::from(state.tools.owner - 1))
            }
            _ => None,
        };
        let degrees = match &state.tools.placing {
            Placing::MainBase(_) => base_ghost
                .as_ref()
                .map_or(0.0, |b| b.turn.hall_rotation() as f32),
            _ => 0.0,
        };
        if let Some((_, scale)) = session.scene.as_ref().and_then(|s| s.ghost) {
            let colors = session.scene.as_ref().map(|s| s.colors.clone());
            let y = crate::map::tools::ground_at(map, x, z);
            session.overlay.ghost = Some((
                glam::Mat4::from_scale_rotation_translation(
                    Vec3::splat(scale as f32),
                    glam::Quat::from_rotation_y(degrees.to_radians()),
                    Vec3::new(x, y, z),
                ),
                owner.and_then(|o| colors?.get(o).copied()),
                why.is_none(),
            ));
        }
        if let (Some(why), Some(at)) = (&why, f.response.hover_pos()) {
            f.reason(at, why);
        }
    }

    fn drag(
        &self,
        _session: &mut Session,
        f: &Frame,
        _pass: &mut Pass,
        _area: &Area,
        drag: &Drag,
        _p: Vec3,
    ) {
        // The box dragged over, and its twin in the mirror.
        f.outline(drag.from, drag.to, crate::theme::SOFT);
        if f.symmetry != Symmetry::None {
            let side = f.blocks.side as i32;
            f.outline(
                f.symmetry.column(drag.from, side),
                f.symmetry.column(drag.to, side),
                Color32::from_rgba_unmultiplied(255, 214, 120, 110),
            );
        }
    }

    /// A click puts the placing down where it lands, unless it may not stand there (the
    /// ghost says why); with a mirror, its twin follows once the map has taken it.
    fn finish(&self, session: &mut Session, f: &Frame, pass: &mut Pass, area: Area, _: bool) {
        let (Some(content), Some(docs), Some(&at)) = (f.content, f.docs, area.path.first()) else {
            return;
        };
        let placing = session.blocks.tools.placing.clone();
        let owner = session.blocks.tools.owner;
        let loaded = session.loaded_at;
        let land = landing(content, &placing, at, session.blocks.tools.free);
        let fits = match (session.map.as_ref(), f.terrain) {
            (Some(map), Some(t)) => problem(map, content, t, &placing, &land, &[]).is_none(),
            _ => true,
        };
        if fits {
            pass.edits
                .extend(place(session, content, docs, &placing, owner, at));
        }
        if fits && f.symmetry != Symmetry::None && placing != Placing::Camera {
            // The mirror's twin: the next player's start, or the next player's unit or
            // building.
            let next = |n: u8| n % 8 + 1;
            session.blocks.requests.twin = Some(Twin {
                placing: match placing {
                    Placing::MainBase(n) => Placing::MainBase(next(n)),
                    other => other,
                },
                // The mirror of where the first landed (not of the pointer), so the twin
                // snaps to the true mirror.
                at: f.symmetry.point([land.x as f32, land.z as f32], f.map_size),
                owner: if owner == 0 { 0 } else { next(owner) },
                after: loaded,
            });
        }
    }
}
