//! Select's work: picking, moving, nudging, turning and deleting what is placed, checked
//! as the simulation would check it.

use super::frame::{Frame, Pass};
use super::*;
use crate::document::Command;
use crate::map::Session;
use crate::map::tools::Picked;
use crate::map::view::{project, step};
use egui::{Color32, Rect, Stroke as Line};
use glam::{Vec2, Vec3};

/// The selection seen through `view_projection` in `rect`: a gold ring round each, the
/// name of one alone. What is still on the map is returned.
pub(super) fn selection_rings(
    painter: &egui::Painter,
    session: &Session,
    map: &canopy_content::map::UtcMap,
    view_projection: glam::Mat4,
    rect: Rect,
) -> Vec<(Picked, String)> {
    let gold = Color32::from_rgb(255, 214, 120);
    let single = session.blocks.selection.items.len() == 1;
    let mut kept = Vec::new();
    for (kind, id) in &session.blocks.selection.items {
        let Some((x, z)) = selection_at(map, *kind, id) else {
            continue;
        };
        kept.push((*kind, id.clone()));
        // Where it stands: its model's foot (a raised mass's), else the ground.
        let y = match picking::of(picking::boxes(session), *kind, id) {
            Some(b) => b.base().y,
            None => crate::map::tools::ground_at(map, x as f32, z as f32),
        };
        let radius = if matches!(kind, Picked::Start | Picked::Base) {
            12.0
        } else {
            3.0
        };
        let points: Vec<_> = (0..=32)
            .filter_map(|k| {
                let a = k as f32 / 32.0 * std::f32::consts::TAU;
                let p = Vec2::new(x as f32, z as f32) + Vec2::from_angle(a) * radius;
                project(view_projection, rect, Vec3::new(p.x, y + 0.3, p.y))
            })
            .collect();
        painter.add(egui::Shape::line(points, Line::new(2.5, gold)));
        if single
            && let Some(p) = project(
                view_projection,
                rect,
                Vec3::new(x as f32, y + 0.3, z as f32),
            )
        {
            painter.text(
                p + egui::vec2(0.0, -14.0),
                egui::Align2::CENTER_BOTTOM,
                match kind {
                    Picked::Start => format!("start of player {id}"),
                    Picked::Base => match map.base_of(id).and_then(|b| b.player) {
                        Some(p) => format!("main base P{p}"),
                        None => format!("expansion {id}"),
                    },
                    _ => id.clone(),
                },
                egui::FontId::proportional(11.0),
                gold,
            );
        }
    }
    kept
}

/// Something placed on the map, as Select holds it.
pub(super) type Placed = (Picked, String);

/// What a click of Select through `ray` (meeting the ground at `ground`) picks, and all
/// that lies there in the order clicks take it: a camera's body first, then
/// `picking::candidates`; a click again where the last one landed takes the next of them
/// (`picking::cycled`).
pub(super) fn click_pick(
    session: &Session,
    ray: &picking::Ray,
    ground: Option<Vec3>,
    screen: picking::Screen,
) -> (Option<Placed>, Vec<Placed>) {
    let mut list = picking::candidates(session, ray, ground, Some(screen));
    if let Some(map) = session.map.as_ref()
        && let Some(id) = cameras::pick(map, screen.view_projection, screen.rect, screen.pointer)
        && !lock::is_locked(map, Picked::Camera, &id)
    {
        let key = (Picked::Camera, id);
        list.retain(|k| *k != key);
        list.insert(0, key);
    }
    let again = session
        .blocks
        .selection
        .last_click
        .is_some_and(|c| c.distance(screen.pointer) <= picking::AGAIN);
    let picked = picking::cycled(&list, &session.blocks.selection.items, again);
    (picked, list)
}

pub(super) fn selection_at(
    map: &canopy_content::map::UtcMap,
    picked: Picked,
    id: &str,
) -> Option<(f64, f64)> {
    match picked {
        Picked::Base => map.base_of(id).map(|b| (b.x, b.z)),
        Picked::Start => map
            .player_starts
            .iter()
            .find(|s| s.player.to_string() == id)
            .map(|s| (s.x, s.z)),
        Picked::Entity => map
            .entities
            .iter()
            .find(|e| e.id == id)
            .map(|e| (e.position.x, e.position.y)),
        Picked::Object => map
            .authoring
            .objects
            .iter()
            .find(|o| o.id == id)
            .map(|o| (o.x, o.z)),
        Picked::Camera => cameras::find(map, id).map(|(_, c)| (c.x, c.y)),
    }
}

/// Player `player`'s start standing at (`x`, `z`) as the game would have it: its own
/// setup (the first race's for a new start), its main hall's door turned to the middle.
pub(super) fn start_at(
    map: &canopy_content::map::UtcMap,
    content: &canopy_content::Content,
    player: u8,
    x: f64,
    z: f64,
) -> canopy_content::map::PlayerStart {
    let setups = || {
        content
            .rules
            .races
            .values()
            .filter_map(|r| r.starting_setup.as_ref())
            .chain(std::iter::once(&content.rules.starting_setup))
    };
    let own = map.player_starts.iter().find(|s| s.player == player);
    let setup = own
        .and_then(|own| setups().find(|s| s.id.as_str() == own.setup))
        .or_else(|| setups().next())
        .unwrap_or(&content.rules.starting_setup);
    let rotation = crate::map::tools::facing_middle(content, setup.hall(), x, z, map.size);
    canopy_content::map::PlayerStart {
        player,
        x,
        z,
        rotation: (rotation != 0).then_some(rotation),
        setup: own.map_or_else(|| setup.id.to_string(), |s| s.setup.clone()),
        main_fort: own.map_or_else(
            || format!("start.player.{player}/main-fort"),
            |s| s.main_fort.clone(),
        ),
        team: None,
    }
}

/// The command that turns start `i` (now `current`) to `rotation`, if it changes.
pub(super) fn turn_start(
    map_doc: &str,
    i: usize,
    current: &serde_json::Value,
    rotation: Option<u32>,
) -> Option<Command> {
    let now = current["rotation"].as_u64().map(|r| r as u32);
    if now.unwrap_or(0) == rotation.unwrap_or(0) {
        return None;
    }
    let pointer = format!("/playerStarts/{i}/rotation");
    Some(match rotation {
        Some(r) => Command::Set {
            document: map_doc.to_string(),
            pointer,
            value: r.into(),
            at: None,
        },
        None => Command::Remove {
            document: map_doc.to_string(),
            pointer,
        },
    })
}

/// The commands that move the selection by whole cells (so placements stay on their cell
/// centres): a start; a camp member with its whole camp and its home; a prop.
pub(super) fn move_selection(
    session: &Session,
    content: Option<&canopy_content::Content>,
    docs: &crate::map::view::Docs,
    picked: Picked,
    id: &str,
    delta: (f64, f64),
) -> Vec<Command> {
    // Snapped by the caller (`snapped_delta`); kept to the millimetre.
    let mm = |v: f64| (v * 1000.0).round() / 1000.0;
    let (dx, dz) = (mm(delta.0), mm(delta.1));
    if dx == 0.0 && dz == 0.0 {
        return Vec::new();
    }
    let map_doc = session.path(canopy_content::map::package::MAP_FILE);
    let set = |document: &str, pointer: String, value: serde_json::Value| Command::Set {
        document: document.to_string(),
        pointer,
        value,
        at: None,
    };
    let f = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0);
    let mut out = Vec::new();
    match picked {
        Picked::Base => out.extend(bases::shift(session, docs, id, (dx, dz))),
        Picked::Start => {
            let starts = docs.map["playerStarts"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if let Some((i, s)) = starts
                .iter()
                .enumerate()
                .find(|(_, s)| s["player"].as_u64().map(|p| p.to_string()).as_deref() == Some(id))
            {
                out.push(set(
                    &map_doc,
                    format!("/playerStarts/{i}/x"),
                    (f(&s["x"]) + dx).into(),
                ));
                out.push(set(
                    &map_doc,
                    format!("/playerStarts/{i}/z"),
                    (f(&s["z"]) + dz).into(),
                ));
                // Its hall's door turns to the middle from where it lands.
                if let (Some(content), Some(map), Some(player)) =
                    (content, session.map.as_ref(), s["player"].as_u64())
                {
                    let start =
                        start_at(map, content, player as u8, f(&s["x"]) + dx, f(&s["z"]) + dz);
                    out.extend(turn_start(&map_doc, i, s, start.rotation));
                }
            }
        }
        Picked::Entity => {
            let camps = docs.map["camps"].as_array().cloned().unwrap_or_default();
            let camp = camps.iter().position(|c| {
                c["members"]
                    .as_array()
                    .is_some_and(|m| m.iter().any(|v| v == id))
            });
            let together = |e: &serde_json::Value| {
                let eid = e["id"].as_str().unwrap_or_default();
                match camp {
                    Some(c) => camps[c]["members"]
                        .as_array()
                        .is_some_and(|m| m.iter().any(|v| v == eid)),
                    None => eid == id,
                }
            };
            for (i, e) in docs.map["entities"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                if together(e) {
                    let p = &e["position"];
                    out.push(set(
                        &map_doc,
                        format!("/entities/{i}/position"),
                        serde_json::json!({"x": f(&p["x"]) + dx, "y": f(&p["y"]) + dz}),
                    ));
                }
            }
            if let Some(c) = camp {
                let home = &camps[c]["home"];
                out.push(set(
                    &map_doc,
                    format!("/camps/{c}/home"),
                    serde_json::json!({"x": f(&home["x"]) + dx, "y": f(&home["y"]) + dz}),
                ));
            }
        }
        Picked::Camera => out.extend(cameras::shift(session, docs, id, (dx, dz))),
        Picked::Object => {
            if let Some((i, o)) = docs.scenery["objects"]
                .as_array()
                .and_then(|o| o.iter().enumerate().find(|(_, o)| o["id"] == id))
            {
                let doc = session.path(canopy_content::map::package::SCENERY_FILE);
                out.push(set(
                    &doc,
                    format!("/objects/{i}/x"),
                    (f(&o["x"]) + dx).into(),
                ));
                out.push(set(
                    &doc,
                    format!("/objects/{i}/z"),
                    (f(&o["z"]) + dz).into(),
                ));
                // Moved by hand, it leaves its patch (D169).
                out.extend(patch::detach(&doc, i, o));
            }
        }
    }
    out
}

/// Everything placed on the map, with where it stands: starts, entities and scenery.
pub(super) fn placed(map: &canopy_content::map::UtcMap) -> Vec<(Picked, String, f64, f64)> {
    // A base is one thing (D167): its start and its fruit are not picked apart.
    let based = |player: u8| map.bases.iter().any(|b| b.player == Some(player));
    let mut out: Vec<(Picked, String, f64, f64)> = map
        .bases
        .iter()
        .map(|b| (Picked::Base, b.id.clone(), b.x, b.z))
        .collect();
    out.extend(
        map.player_starts
            .iter()
            .filter(|s| !based(s.player))
            .map(|s| (Picked::Start, s.player.to_string(), s.x, s.z)),
    );
    out.extend(
        map.entities
            .iter()
            .filter(|e| map.base_of(&e.id).is_none())
            .map(|e| (Picked::Entity, e.id.clone(), e.position.x, e.position.y)),
    );
    out.extend(
        map.authoring
            .objects
            .iter()
            .map(|o| (Picked::Object, o.id.clone(), o.x, o.z)),
    );
    out.extend(
        cameras::of(map)
            .iter()
            .map(|c| (Picked::Camera, c.id.clone(), c.x, c.y)),
    );
    out
}

/// A drag of the selection by `delta`, snapped: by the building lattice (2 cells) when a
/// building, a start or a node moves, so they stay on it; by whole metres when a unit or
/// camp moves (cell centres), or when Place snaps; otherwise as it is.
pub(super) fn snapped_delta(
    session: &Session,
    content: Option<&canopy_content::Content>,
    delta: (f64, f64),
) -> (f64, f64) {
    let step = if lattice(session, content) {
        2.0
    } else if !session.blocks.tools.free || on_cells(session) {
        1.0
    } else {
        return delta;
    };
    (
        (delta.0 / step).round() * step,
        (delta.1 / step).round() * step,
    )
}

/// Whether the selection holds a building, a start or a node: it moves by whole blocks,
/// to stay on the building lattice.
pub(super) fn lattice(session: &Session, content: Option<&canopy_content::Content>) -> bool {
    session
        .blocks
        .selection
        .items
        .iter()
        .any(|(kind, id)| match kind {
            Picked::Start | Picked::Base => true,
            Picked::Entity => session
                .map
                .as_ref()
                .and_then(|m| m.entities.iter().find(|e| &e.id == id))
                .and_then(|e| content?.definition(e.definition.as_str()))
                .is_some_and(|d| d.kind == canopy_content::game::Kind::Building),
            Picked::Object | Picked::Camera => false,
        })
}

/// Whether the selection holds a unit, an item or a camp's member: it moves by whole
/// metres, to stay on cell centres.
pub(super) fn on_cells(session: &Session) -> bool {
    session
        .blocks
        .selection
        .items
        .iter()
        .any(|(kind, _)| *kind == Picked::Entity)
}

/// What a move of the selection carries along: every selected thing, a camp member's
/// whole camp; each with where it stands.
pub(super) fn carried(session: &Session) -> Vec<(Picked, String, f64, f64)> {
    let Some(map) = session.map.as_ref() else {
        return Vec::new();
    };
    let selected = &session.blocks.selection.items;
    let mut ids: std::collections::BTreeSet<String> = selected
        .iter()
        .filter(|(k, _)| *k == Picked::Entity)
        .map(|(_, id)| id.clone())
        .collect();
    for camp in &map.camps {
        if camp.members.iter().any(|m| ids.contains(m)) {
            ids.extend(camp.members.iter().cloned());
        }
    }
    placed(map)
        .into_iter()
        .filter(|(kind, id, _, _)| match kind {
            Picked::Entity => ids.contains(id),
            other => selected.contains(&(*other, id.clone())),
        })
        .collect()
}

/// The simulation's view of the map's terrain, made again when the map changes.
pub(super) fn sim_terrain(
    session: &mut Session,
    content: &canopy_content::Content,
) -> Option<std::sync::Arc<canopy_sim::terrain::Terrain>> {
    if let Some((at, terrain)) = &session.sim_terrain
        && *at == session.loaded_at
    {
        return Some(terrain.clone());
    }
    let map = session.map.as_ref()?;
    let terrain = std::sync::Arc::new(canopy_sim::terrain::Terrain::compile(map, content).ok()?);
    session.sim_terrain = Some((session.loaded_at, terrain.clone()));
    Some(terrain)
}

/// The cells taken by buildings and starts (a start: its every fort and worker
/// formation), but for those in `ignore`.
pub(super) fn taken_cells(
    map: &canopy_content::map::UtcMap,
    content: &canopy_content::Content,
    terrain: &canopy_sim::terrain::Terrain,
    ignore: &[(Picked, String)],
) -> Vec<(String, canopy_sim::terrain::CellBounds)> {
    use canopy_sim::terrain::footprint::{Extent, footprint_cells};
    let skip = |kind: Picked, id: &str| ignore.iter().any(|(k, i)| *k == kind && i == id);
    let mut out = Vec::new();
    for e in &map.entities {
        if skip(Picked::Entity, &e.id) {
            continue;
        }
        if let Some(d) = content.definition(e.definition.as_str())
            && d.kind == canopy_content::game::Kind::Building
        {
            let cells = footprint_cells(
                e.position.x,
                e.position.y,
                Extent::of(d.footprint.as_ref()),
                e.rotation,
            );
            out.push((d.name.clone(), cells));
        }
    }
    for s in &map.player_starts {
        if skip(Picked::Start, &s.player.to_string()) {
            continue;
        }
        if let Some(cells) = canopy_sim::mapcheck::start_area(map, content, terrain, s) {
            out.push((format!("start {}", s.player), cells));
        }
    }
    out
}

/// Why `placing` may not stand at `land` as the game would check it (for a start, the
/// start's rules and room from the other starts; for a unit or building, open ground in
/// the playable area, a building's flat foundation clear of other buildings and starts),
/// ignoring what is in `ignore` (what a drag moves).
pub(super) fn problem(
    map: &canopy_content::map::UtcMap,
    content: &canopy_content::Content,
    terrain: &canopy_sim::terrain::Terrain,
    placing: &Placing,
    land: &Landing,
    ignore: &[(Picked, String)],
) -> Option<String> {
    use canopy_sim::terrain::footprint::{Extent, footprint_cells};
    let overlap = |cells: canopy_sim::terrain::CellBounds| {
        taken_cells(map, content, terrain, ignore)
            .into_iter()
            .find(|(_, other)| {
                cells.min_x <= other.max_x
                    && other.min_x <= cells.max_x
                    && cells.min_y <= other.max_y
                    && other.min_y <= cells.max_y
            })
            .map(|(name, _)| format!("Overlaps {name}"))
    };
    let definition = match placing {
        Placing::Definition(id) => content.definition(id),
        // Bases are checked whole (`bases::problem`).
        Placing::MainBase(_) | Placing::Expansion => return None,
        Placing::Camp(_) => content
            .definitions
            .iter()
            .find(|d| d.behaviors.camp_defense.is_some()),
        Placing::Scenery(_) | Placing::Camera => return None,
    }?;
    if let Some(error) =
        canopy_sim::mapcheck::site_problem(map, terrain, definition, land.x, land.z, land.rotation)
    {
        return Some(error);
    }
    if definition.kind == canopy_content::game::Kind::Building {
        let cells = footprint_cells(
            land.x,
            land.z,
            Extent::of(definition.footprint.as_ref()),
            land.rotation,
        );
        return overlap(cells);
    }
    None
}

/// Whether the selection may move by `delta` (already snapped): every start, building
/// and unit it carries must stand where it lands, by [`problem`]'s rules, clear of what
/// does not move.
pub(super) fn move_fits(
    session: &Session,
    content: &canopy_content::Content,
    terrain: Option<&canopy_sim::terrain::Terrain>,
    delta: (f64, f64),
) -> Result<(), String> {
    let (Some(map), Some(terrain)) = (session.map.as_ref(), terrain) else {
        return Ok(());
    };
    let items = carried(session);
    let ignore: Vec<(Picked, String)> =
        items.iter().map(|(k, id, _, _)| (*k, id.clone())).collect();
    for (kind, id, x, z) in &items {
        if *kind == Picked::Base {
            let Some(mut base) = map.base_of(id).cloned() else {
                continue;
            };
            base.x += delta.0;
            base.z += delta.1;
            if let Some(why) = bases::problem(map, content, terrain, &base) {
                return Err(why);
            }
            continue;
        }
        let (placing, rotation) = match kind {
            Picked::Base | Picked::Start => continue,
            Picked::Entity => match map.entities.iter().find(|e| &e.id == id) {
                Some(e) => (Placing::Definition(e.definition.to_string()), e.rotation),
                None => continue,
            },
            Picked::Object | Picked::Camera => continue,
        };
        let land = Landing {
            x: x + delta.0,
            z: z + delta.1,
            footprint: None,
            rotation,
        };
        if let Some(why) = problem(map, content, terrain, &placing, &land, &ignore) {
            return Err(why);
        }
    }
    Ok(())
}

/// Why something may not stand where the pointer is: a label beside the pointer.
pub(super) fn reason(painter: &egui::Painter, at: egui::Pos2, why: &str) {
    let galley = painter.layout_no_wrap(
        why.to_string(),
        egui::FontId::proportional(12.0),
        Color32::from_rgb(255, 150, 140),
    );
    let place = at + egui::vec2(18.0, 16.0);
    let back = Rect::from_min_size(place, galley.size()).expand2(egui::vec2(7.0, 4.0));
    painter.rect(
        back,
        5,
        Color32::from_black_alpha(200),
        Line::new(1.0, Color32::from_rgb(200, 70, 60)),
        egui::StrokeKind::Inside,
    );
    painter.galley(place, galley, Color32::WHITE);
}

/// The commands that move the whole selection by `delta` (already snapped): each camp
/// once, however many of its members are selected.
pub(super) fn move_all(
    session: &Session,
    content: Option<&canopy_content::Content>,
    docs: &crate::map::view::Docs,
    delta: (f64, f64),
) -> Vec<Command> {
    let camps = docs.map["camps"].as_array().cloned().unwrap_or_default();
    let group = |id: &str| -> String {
        if let Some(c) = camps.iter().position(|c| {
            c["members"]
                .as_array()
                .is_some_and(|m| m.iter().any(|v| v == id))
        }) {
            return format!("camp {c}");
        }
        id.to_string()
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for (kind, id) in &session.blocks.selection.items {
        let key = match kind {
            Picked::Entity => format!("e {}", group(id)),
            Picked::Start => format!("s {id}"),
            Picked::Base => format!("b {id}"),
            Picked::Object => format!("o {id}"),
            Picked::Camera => format!("c {id}"),
        };
        if seen.insert(key) {
            out.extend(move_selection(session, content, docs, *kind, id, delta));
        }
    }
    out
}

/// The arrow keys nudge Select's selection as seen on screen (Left and Right across the
/// view, Up away from the viewer, each along the world axis nearest that way): a metre a
/// press, four with Shift (buildings, starts and nodes always 2 cells, the building
/// lattice), by the drag's rules: refused, with the reason, where something may not stand. With Alt, Up
/// and Down raise and lower the selected scenery instead (`lift_selection`). Presses in a
/// row on one selection fold into one undo step.
fn nudge(f: &Frame, session: &mut Session, edits: &mut Vec<crate::tabs::Edit>) {
    let (response, input, content, docs, terrain) =
        (f.response, f.input, f.content, f.docs, f.terrain);
    // Not while a widget has the keyboard (a field typed in, a focused button the arrows
    // walk egui's focus from).
    let typing = f.typing;
    if !response.hovered() || typing || input.modifiers.command {
        return;
    }
    let Some(docs) = docs else {
        return;
    };
    // Screen right on the ground is (cos, -sin) of the camera's yaw, away (-sin, -cos).
    let (s, c) = session.camera.yaw.sin_cos();
    let (right, away) = (Vec2::new(c, -s), Vec2::new(-s, -c));
    let Some((key, way)) = [
        (egui::Key::ArrowLeft, -right),
        (egui::Key::ArrowRight, right),
        (egui::Key::ArrowUp, away),
        (egui::Key::ArrowDown, -away),
    ]
    .into_iter()
    .find(|(key, _)| input.key_pressed(*key)) else {
        return;
    };
    // The key's own modifiers: Shift (or Alt) held as it went down.
    let held = |m: fn(&egui::Modifiers) -> bool| {
        m(&input.modifiers)
            || input.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. }
                    if *k == key && m(modifiers))
            })
    };
    let shift = held(|m| m.shift);
    if held(|m| m.alt) {
        let up = match key {
            egui::Key::ArrowUp => 1.0,
            egui::Key::ArrowDown => -1.0,
            _ => return,
        };
        let commands = lift_selection(session, docs, up * if shift { 1.0 } else { 0.1 });
        if !commands.is_empty() {
            let mut edit = step(session, "Raise", commands);
            edit.merge = Some(format!(
                "lift {} {:?}",
                session.root, session.blocks.selection.items
            ));
            edits.push(edit);
        }
        return;
    }
    // A block's 4 cells, Shift a cell, a base by its building lattice.
    let cells = if lattice(session, content) {
        2.0
    } else if shift {
        1.0
    } else {
        4.0
    };
    let (dx, dz) = if way.x.abs() >= way.y.abs() {
        (way.x.signum(), 0.0)
    } else {
        (0.0, way.y.signum())
    };
    let delta = (f64::from(dx) * cells, f64::from(dz) * cells);
    let fits = match content {
        Some(content) => move_fits(session, content, terrain, delta),
        None => Ok(()),
    };
    match fits {
        Ok(()) => {
            session.blocks.selection.refused = None;
            let commands = move_all(session, content, docs, delta);
            if !commands.is_empty() {
                let mut edit = step(session, "Nudge", commands);
                edit.merge = Some(format!(
                    "nudge {} {:?}",
                    session.root, session.blocks.selection.items
                ));
                edits.push(edit);
            }
        }
        Err(why) => session.blocks.selection.refused = Some((why, input.time)),
    }
}

/// Raises (or with a negative `by`, lowers) every selected piece of scenery by `by`
/// metres: its elevation over the ground, or its height when it stands at an absolute one.
pub(super) fn lift_selection(
    session: &Session,
    docs: &crate::map::view::Docs,
    by: f64,
) -> Vec<Command> {
    let Some(objects) = docs.scenery["objects"].as_array() else {
        return Vec::new();
    };
    let document = session.path(canopy_content::map::package::SCENERY_FILE);
    objects
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            session
                .blocks
                .selection
                .items
                .iter()
                .any(|(kind, id)| *kind == Picked::Object && o["id"].as_str() == Some(id))
        })
        .map(|(i, o)| {
            let at = o["elevation"].as_f64().unwrap_or(0.0) + by;
            Command::Set {
                document: document.clone(),
                pointer: format!("/objects/{i}/elevation"),
                value: serde_json::json!((at * 1000.0).round() / 1000.0),
                at: None,
            }
        })
        .collect()
}

/// Turns everything Select holds by `by` degrees, each round its own origin (D142): a
/// unit, a camera or a piece of scenery by `by`, a building and a start by a quarter turn
/// its way, checked as the game checks them (one that would not stand stays, and the
/// view says why). Presses in a row fold into one undo step.
pub(super) fn turn_selection(
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&crate::map::view::Docs>,
    by: f64,
    time: f64,
) -> Option<crate::tabs::Edit> {
    let (Some(content), Some(docs)) = (content, docs) else {
        return None;
    };
    let terrain = sim_terrain(session, content);
    let map = session.map.clone()?;
    let map_doc = session.path(canopy_content::map::package::MAP_FILE);
    let set = |document: &str, pointer: String, value: serde_json::Value| Command::Set {
        document: document.to_string(),
        pointer,
        value,
        at: None,
    };
    let quarter = if by < 0.0 { -90.0 } else { 90.0 };
    let mut commands = Vec::new();
    let mut refused = None;
    // A base turns its fruit round its hall spot by eighths (Shift: a quarter turn).
    let eighths = (if by.abs() >= 90.0 { 2 } else { 1 }) * if by < 0.0 { -1 } else { 1 };
    let mut turned_bases = Vec::new();
    for (kind, id) in session.blocks.selection.items.clone() {
        match kind {
            Picked::Base => {
                let Some(base) = bases::turned(&map, &id, eighths) else {
                    continue;
                };
                if let Some(t) = &terrain
                    && let Some(why) = bases::problem(&map, content, t, &base)
                {
                    refused = Some(why);
                    continue;
                }
                turned_bases.push(base);
            }
            Picked::Start => {
                let Some((i, start)) = map
                    .player_starts
                    .iter()
                    .enumerate()
                    .find(|(_, s)| s.player.to_string() == id)
                else {
                    continue;
                };
                let rotation = (f64::from(start.rotation.unwrap_or(0)) + quarter).rem_euclid(360.0);
                let mut turned = start_at(&map, content, start.player, start.x, start.z);
                turned.rotation = (rotation != 0.0).then_some(rotation as u32);
                if let Some(t) = &terrain
                    && let Err(why) = canopy_sim::mapcheck::start_problem(&map, content, t, &turned)
                {
                    refused = Some(why);
                    continue;
                }
                let current = &docs.map["playerStarts"][i];
                commands.extend(turn_start(&map_doc, i, current, turned.rotation));
            }
            Picked::Entity => {
                let Some((i, entity)) = map.entities.iter().enumerate().find(|(_, e)| e.id == id)
                else {
                    continue;
                };
                // Its place in map.json's entities, which edits address.
                let index = docs.map["entities"]
                    .as_array()
                    .and_then(|list| list.iter().position(|e| e["id"] == id.as_str()))
                    .unwrap_or(i);
                let (rotation, x, z) =
                    match turned_entity(&map, content, terrain.as_deref(), entity, by) {
                        Ok(turned) => turned,
                        Err(why) => {
                            refused = Some(why);
                            continue;
                        }
                    };
                commands.extend(turn_commands(&map_doc, index, entity, rotation, x, z));
            }
            Picked::Object => {
                if let Some((i, o)) = docs.scenery["objects"]
                    .as_array()
                    .and_then(|o| o.iter().enumerate().find(|(_, o)| o["id"] == id.as_str()))
                {
                    let yaw = o["yaw"].as_f64().unwrap_or(0.0);
                    let turned = (yaw + by.to_radians()).rem_euclid(std::f64::consts::TAU);
                    commands.push(set(
                        &session.path(canopy_content::map::package::SCENERY_FILE),
                        format!("/objects/{i}/yaw"),
                        serde_json::json!(turned),
                    ));
                    commands.extend(patch::detach(
                        &session.path(canopy_content::map::package::SCENERY_FILE),
                        i,
                        o,
                    ));
                }
            }
            Picked::Camera => {
                if let Some((i, c)) = docs.map["mission"]["cameras"].as_array().and_then(|list| {
                    list.iter()
                        .enumerate()
                        .find(|(_, c)| c["id"] == id.as_str())
                }) {
                    let yaw = c["yaw"].as_f64().unwrap_or(0.0) + by;
                    // Within a turn either way of north.
                    let yaw = (yaw + 180.0).rem_euclid(360.0) - 180.0;
                    commands.push(set(
                        &map_doc,
                        format!("/mission/cameras/{i}/yaw"),
                        serde_json::json!(yaw),
                    ));
                }
            }
        }
    }
    session.blocks.selection.refused = refused.map(|why| (why, time));
    for base in &turned_bases {
        commands.extend(bases::put(session, docs, base, "Turn").commands);
    }
    if commands.is_empty() {
        return None;
    }
    let mut edit = step(session, "Turn", commands);
    edit.merge = Some(format!(
        "turn {} {:?}",
        session.root, session.blocks.selection.items
    ));
    Some(edit)
}

/// Entity `entity` turned by `by` degrees: a building by a quarter turn that way, its
/// centre kept on the building lattice, refused where it would not stand; anything else
/// by `by`. Its rotation and where it stands.
pub(super) fn turned_entity(
    map: &canopy_content::map::UtcMap,
    content: &canopy_content::Content,
    terrain: Option<&canopy_sim::terrain::Terrain>,
    entity: &canopy_content::placement::Placement,
    by: f64,
) -> Result<(f64, f64, f64), String> {
    let (x, z) = (entity.position.x, entity.position.y);
    let definition = content.definition(entity.definition.as_str());
    if !definition.is_some_and(|d| d.kind == canopy_content::game::Kind::Building) {
        return Ok(((entity.rotation + by).rem_euclid(360.0), x, z));
    }
    let quarter = if by < 0.0 { -90.0 } else { 90.0 };
    let rotation = (entity.rotation + quarter).rem_euclid(360.0);
    let (x, z) = match definition.and_then(|d| d.footprint.as_ref()) {
        Some(f) if (rotation / 90.0).round() as i64 % 2 == 1 => on_lattice(x, z, f.depth, f.width),
        Some(f) => on_lattice(x, z, f.width, f.depth),
        None => (x, z),
    };
    let why = terrain.and_then(|t| {
        problem(
            map,
            content,
            t,
            &Placing::Definition(entity.definition.to_string()),
            &Landing {
                x,
                z,
                footprint: None,
                rotation,
            },
            &[(Picked::Entity, entity.id.clone())],
        )
    });
    match why {
        Some(why) => Err(why),
        None => Ok((rotation, x, z)),
    }
}

/// The commands that give entity `index` of `map_doc` (`entity`) its new `rotation` and
/// place (`x`, `z`).
pub(super) fn turn_commands(
    map_doc: &str,
    index: usize,
    entity: &canopy_content::placement::Placement,
    rotation: f64,
    x: f64,
    z: f64,
) -> Vec<Command> {
    let set = |pointer: String, value: serde_json::Value| Command::Set {
        document: map_doc.to_string(),
        pointer,
        value,
        at: None,
    };
    let mut commands = vec![set(
        format!("/entities/{index}/rotation"),
        serde_json::json!(rotation),
    )];
    if (x, z) != (entity.position.x, entity.position.y) {
        commands.push(set(
            format!("/entities/{index}/position"),
            serde_json::json!({"x": x, "y": z}),
        ));
    }
    commands
}

/// Select (D142, D192): a click picks what is nearest, Shift adds or takes away, a drag
/// from the selection moves it, any other drag selects what stands in its rectangle; Q
/// and E turn it, the arrows nudge it, Delete removes it.
pub(super) struct Hooks;

impl Tool for Hooks {
    fn keys(&self, session: &mut Session, input: &egui::InputState, pass: &mut Pass) {
        // Q and E turn what Select holds, 15° a press (Shift: a quarter turn).
        if session.blocks.selection.items.is_empty() {
            return;
        }
        for (key, sign) in [(egui::Key::Q, -1.0), (egui::Key::E, 1.0)] {
            if input.key_pressed(key) {
                let shifted = input.modifiers.shift
                    || input.events.iter().any(|e| {
                        matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. }
                            if *k == key && modifiers.shift)
                    });
                pass.turn = Some(sign * if shifted { 90.0 } else { 15.0 });
            }
        }
    }

    /// Outlines what a click would pick: its model box, or a ring. Over something locked
    /// (D175) and nothing else, its outline shows faint with a lock beside the pointer:
    /// why a click picks nothing there.
    fn hover(
        &self,
        session: &mut Session,
        f: &Frame,
        _pass: &mut Pass,
        _op: &mut BlockOp,
        _c: (i32, i32),
        p: Vec3,
    ) {
        let (picked, count) = match (&f.ray, f.pointer) {
            (Some(r), Some(q)) => {
                let (picked, list) = click_pick(session, r, Some(p), f.screen(q));
                if list.len() > 1
                    && let Some(i) = picked
                        .as_ref()
                        .and_then(|k| list.iter().position(|c| c == k))
                {
                    f.painter.text(
                        q + egui::vec2(14.0, -14.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("{} of {}", i + 1, list.len()),
                        egui::FontId::proportional(11.0),
                        Color32::from_white_alpha(200),
                    );
                }
                (picked, list.len())
            }
            _ => (None, 0),
        };
        let Some(map) = session.map.as_ref() else {
            return;
        };
        if picked.is_none()
            && let Some(ray) = &f.ray
            && let Some((kind, id)) = picking::under_any(session, ray, Some(p))
            && lock::is_locked(map, kind, &id)
        {
            let faint = Color32::from_white_alpha(60);
            if let Some(b) = picking::of(picking::boxes(session), kind, &id) {
                f.wire(b, faint);
            } else if let Some((x, z)) = selection_at(map, kind, &id) {
                let y = crate::map::tools::ground_at(map, x as f32, z as f32);
                f.ring(map, Vec3::new(x as f32, y, z as f32), 3.0, faint);
            }
            if let Some(at) = f.response.hover_pos() {
                lock::mark(&f.painter, at);
            }
        }
        if let Some((kind, id)) = &picked {
            if let Some(b) = picking::of(picking::boxes(session), *kind, id) {
                f.wire(b, Color32::from_white_alpha(170));
            } else if let Some((x, z)) = selection_at(map, *kind, id) {
                let y = crate::map::tools::ground_at(map, x as f32, z as f32);
                let radius = if matches!(kind, Picked::Start | Picked::Base) {
                    8.0
                } else {
                    3.0
                };
                f.ring(
                    map,
                    Vec3::new(x as f32, y, z as f32),
                    radius,
                    Color32::from_white_alpha(170),
                );
            }
        }
        session.blocks.selection.hovered = picked;
        session.blocks.selection.hovered_count = count;
    }

    /// A drag that took hold of the selection: it follows the pointer, snapped as it will
    /// land, red where something may not stand.
    fn drag(
        &self,
        session: &mut Session,
        f: &Frame,
        _pass: &mut Pass,
        _op: &BlockOp,
        drag: &Drag,
        p: Vec3,
    ) {
        // A grabbed selection follows the pointer over its level plane.
        let at = drag
            .grab
            .and_then(|y| f.ray.as_ref()?.on_plane(y))
            .map_or(Vec2::new(p.x, p.z), |q| Vec2::new(q.x, q.z));
        let (Some(a), Some(content), Some(map)) =
            (drag.path.first(), f.content, session.map.as_ref())
        else {
            return;
        };
        if drag.grab.is_none() {
            return;
        }
        let delta = snapped_delta(
            session,
            Some(content),
            (f64::from(at.x - a[0]), f64::from(at.y - a[1])),
        );
        let fits = move_fits(session, content, f.terrain, delta);
        let color = if fits.is_ok() {
            Color32::from_rgb(255, 214, 120)
        } else {
            Color32::from_rgb(240, 90, 80)
        };
        let keys = session
            .scene
            .as_ref()
            .map(|s| s.keys.clone())
            .unwrap_or_default();
        let mut moved = Vec::new();
        for (kind, id, x, z) in carried(session) {
            let (nx, nz) = ((x + delta.0) as f32, (z + delta.1) as f32);
            let y = crate::map::tools::ground_at(map, nx, nz);
            let radius = if matches!(kind, Picked::Start | Picked::Base) {
                8.0
            } else {
                3.0
            };
            f.ring(map, Vec3::new(nx, y, nz), radius, color);
            // A base shows where it lands whole (its models stay till the drop).
            if kind == Picked::Base {
                if let Some(mut base) = map.base_of(&id).cloned() {
                    base.x += delta.0;
                    base.z += delta.1;
                    let to_screen = |q: Vec3| f.project(q);
                    let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
                    bases::draw(&f.painter, &to_screen, &ground, content, &base, color);
                }
            } else if let Some(i) = keys.iter().position(|k| k.0 == kind && k.1 == id) {
                moved.push((i, Vec3::new(nx, y, nz)));
            }
        }
        if let (Err(why), Some(at)) = (&fits, f.response.hover_pos()) {
            f.reason(at, why);
        }
        session.overlay.moved = moved;
    }

    /// A drag that begins on the selection (by the ray, or near it on screen; whatever
    /// else lies there too) takes hold of it where the ray meets it.
    fn begin(
        &self,
        session: &mut Session,
        f: &Frame,
        origin: Option<egui::Pos2>,
        p: Vec3,
    ) -> Option<f32> {
        let o = origin?;
        let ray = f.ray_at(o);
        let item = picking::candidates(session, &ray, Some(p), Some(f.screen(o)))
            .into_iter()
            .find(|c| session.blocks.selection.items.contains(c))?;
        let held = picking::of(picking::boxes(session), item.0, &item.1)
            .and_then(|b| b.hit(&ray))
            .map(|t| ray.at(t).y);
        Some(held.unwrap_or(p.y))
    }

    fn finish(
        &self,
        session: &mut Session,
        f: &Frame,
        pass: &mut Pass,
        op: BlockOp,
        grabbed: bool,
    ) {
        let moved = match (op.path.first(), op.path.last()) {
            (Some(a), Some(b)) if op.path.len() > 1 => {
                Some((f64::from(b[0] - a[0]), f64::from(b[1] - a[1])))
            }
            _ => None,
        };
        match (moved, f.docs) {
            // A drag that begins on the selection moves all of it; where something may
            // not stand, the move does not happen.
            (Some(delta), Some(docs)) if grabbed => {
                let snapped = snapped_delta(session, f.content, delta);
                let fits = match f.content {
                    Some(content) => move_fits(session, content, f.terrain, snapped),
                    None => Ok(()),
                };
                if fits.is_ok() {
                    let commands = move_all(session, f.content, docs, snapped);
                    if !commands.is_empty() {
                        pass.edits.push(step(session, "Move", commands));
                    }
                }
            }
            (Some(_), _) => select_in_box(session, f, &op.path),
            _ => click(session, f, &op.path),
        }
    }

    fn overlay(&self, session: &mut Session, f: &Frame, pass: &mut Pass) {
        // The rectangle a drag is drawing.
        if let (Some(drag), Some(map), Some(pointer)) = (
            session.blocks.drag.as_ref(),
            session.map.as_ref(),
            f.response.hover_pos().or(f.response.interact_pointer_pos()),
        ) && let Some(a) = drag.path.first()
            && drag.grab.is_none()
        {
            let y = crate::map::tools::ground_at(map, a[0], a[1]);
            if let Some(start) = f.project(Vec3::new(a[0], y, a[1])) {
                let area = Rect::from_two_pos(start, pointer);
                f.painter.rect(
                    area,
                    2,
                    Color32::from_rgba_unmultiplied(255, 214, 120, 18),
                    Line::new(1.0, Color32::from_rgb(255, 214, 120)),
                    egui::StrokeKind::Inside,
                );
            }
        }
        ramps::held(session, f, pass);
        // The selection: a ring round each, the name of one alone; Delete takes it away (a
        // camp member its camp).
        if !session.blocks.selection.items.is_empty() {
            let mut kept = Vec::new();
            if let Some(map) = session.map.as_ref() {
                kept = selection_rings(&f.painter, session, map, f.view_projection, f.rect);
                if let Some((other, projection)) = f.other {
                    let mut painter = f.painter.clone();
                    painter.set_clip_rect(other);
                    selection_rings(&painter, session, map, projection, other);
                }
            }
            session.blocks.selection.items = kept;
            if f.keys()
                && (f.input.key_pressed(egui::Key::Delete)
                    || f.input.key_pressed(egui::Key::Backspace))
                && let Some(docs) = f.docs
            {
                let commands =
                    crate::map::view::delete_all(session, docs, &session.blocks.selection.items);
                if !commands.is_empty() {
                    pass.edits.push(step(session, "Delete", commands));
                    session.blocks.selection.items.clear();
                }
            } else if f.keys() && f.input.key_pressed(egui::Key::Escape) {
                // Escape lets the selection go, as every tool lets go what it holds.
                session.blocks.selection.items.clear();
            }
            nudge(f, session, &mut pass.edits);
        }
        // A refused nudge says why for a moment.
        if let Some((why, at)) = session.blocks.selection.refused.clone() {
            if f.input.time - at < 2.5 {
                f.reason(f.pointer.unwrap_or(f.rect.center()), &why);
                f.painter
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
            } else {
                session.blocks.selection.refused = None;
            }
        }
    }
}

/// A drag along `path` that did not hold the selection selects what stands in its
/// rectangle (Shift adds to the selection): what has a model box when its middle is in,
/// as seen; anything else by where it stands on the ground.
fn select_in_box(session: &mut Session, f: &Frame, path: &[[f32; 2]]) {
    let (Some(a), Some(b), Some(map)) = (path.first(), path.last(), session.map.as_ref()) else {
        return;
    };
    let corner = |p: &[f32; 2]| {
        let y = crate::map::tools::ground_at(map, p[0], p[1]);
        f.project(Vec3::new(p[0], y, p[1]))
    };
    let (Some(a), Some(b)) = (corner(a), corner(b)) else {
        return;
    };
    let area = Rect::from_two_pos(a, b);
    let boxes = picking::boxes(session);
    let locked = lock::locked(map);
    let inside: Vec<(Picked, String)> = placed(map)
        .into_iter()
        .filter(|(kind, id, _, _)| !locked.contains(&(*kind, id.clone())))
        .filter(|(kind, id, x, z)| {
            let at = match picking::of(boxes, *kind, id) {
                Some(b) => b.centre(),
                None => {
                    let (x, z) = (*x as f32, *z as f32);
                    Vec3::new(x, crate::map::tools::ground_at(map, x, z), z)
                }
            };
            f.project(at).is_some_and(|p| area.contains(p))
        })
        .map(|(kind, id, _, _)| (kind, id))
        .collect();
    if !f.shift {
        session.blocks.selection.items.clear();
    }
    for item in inside {
        if !session.blocks.selection.items.contains(&item) {
            session.blocks.selection.items.push(item);
        }
    }
}

/// A click picks what is nearest (a camera by its body too); Shift adds it or takes it
/// away. Where the click was (the press is over by now, so its origin is gone): a
/// camera's body there, else what the ray meets first. A click again where the last one
/// landed takes the next of what lies there (Shift adds the first).
fn click(session: &mut Session, f: &Frame, path: &[[f32; 2]]) {
    let Some(at) = path.first() else {
        return;
    };
    let adding = f.shift;
    let picked = match f.input.pointer.interact_pos() {
        Some(o) => {
            let (picked, list) =
                click_pick(session, &f.ray_at(o), f.pick_at(session, o), f.screen(o));
            session.blocks.selection.last_click = Some(o);
            if adding {
                list.first().cloned()
            } else {
                picked
            }
        }
        None => crate::map::view::nearest_where(session, at[0], at[1], |kind, id| {
            session
                .map
                .as_ref()
                .is_none_or(|m| !lock::is_locked(m, kind, id))
        }),
    };
    // A patch's piece picks its patch, whole (D169; Alt: the piece).
    let picked = patch::claim(session, picked, f.input.modifiers.alt);
    // Nothing else there: a ramp by its ground (D160).
    let ramp = picked
        .is_none()
        .then(|| f.blocks.ramp_under(at[0], at[1]))
        .flatten();
    // In Layout, a ramp on an outline: the Outlines tool holds it (D191).
    let edge_ramp = (picked.is_none() && ramp.is_none() && f.layout_mode)
        .then(|| outlines::ramp_under(f.blocks, *at))
        .flatten();
    if !adding || ramp.is_some() {
        session.blocks.selection.ramp = ramp;
        session.blocks.selection.ramp_refused = None;
    }
    let selection = &mut session.blocks.selection.items;
    if ramp.is_some() {
        selection.clear();
    }
    match picked {
        Some(item) if adding => match selection.iter().position(|s| *s == item) {
            Some(i) => {
                selection.remove(i);
            }
            None => selection.push(item),
        },
        Some(item) => *selection = vec![item],
        None if !adding => selection.clear(),
        None => {}
    }
    if let Some((id, k)) = edge_ramp {
        session.blocks.selection.items.clear();
        outlines::hold_ramp(session, &id, k);
    }
}
