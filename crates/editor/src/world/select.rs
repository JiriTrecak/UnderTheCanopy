//! Select's work: picking, moving, nudging, turning and deleting what is placed, checked
//! as the simulation would check it.

use super::*;
use crate::document::Command;
use crate::map::Session;
use crate::map::tools::Picked;
use crate::map::view::{project, step};
use egui::{Color32, Rect, Stroke as Line, Ui};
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
    let single = session.blocks.selection.len() == 1;
    let mut kept = Vec::new();
    for (kind, id) in &session.blocks.selection {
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
        .last_click
        .is_some_and(|c| c.distance(screen.pointer) <= picking::AGAIN);
    let picked = picking::cycled(&list, &session.blocks.selection, again);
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
/// centres): a start; a camp member with its whole camp and its home; an amber crystal
/// with the rest of its site; a prop.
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
    let map_doc = session.path("map.json");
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
            // A site's crystals share their id up to the last dot (mine.3.0, mine.3.1…).
            let site = id
                .starts_with("mine.")
                .then(|| id.rsplit_once('.').map(|(head, _)| format!("{head}.")))
                .flatten();
            let together = |e: &serde_json::Value| {
                let eid = e["id"].as_str().unwrap_or_default();
                match (camp, &site) {
                    (Some(c), _) => camps[c]["members"]
                        .as_array()
                        .is_some_and(|m| m.iter().any(|v| v == eid)),
                    (None, Some(site)) => eid.starts_with(site.as_str()),
                    (None, None) => eid == id,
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
                let doc = session.path("scenery.json");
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
    } else if !session.blocks.free || on_cells(session) {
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
        .iter()
        .any(|(kind, _)| *kind == Picked::Entity)
}

/// What a move of the selection carries along: every selected thing, a camp member's
/// whole camp, an old amber site's every node; each with where it stands.
pub(super) fn carried(session: &Session) -> Vec<(Picked, String, f64, f64)> {
    let Some(map) = session.map.as_ref() else {
        return Vec::new();
    };
    let selected = &session.blocks.selection;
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
    let sites: Vec<String> = ids
        .iter()
        .filter(|id| id.starts_with("mine."))
        .filter_map(|id| id.rsplit_once('.').map(|(head, _)| format!("{head}.")))
        .collect();
    placed(map)
        .into_iter()
        .filter(|(kind, id, _, _)| match kind {
            Picked::Entity => ids.contains(id) || sites.iter().any(|s| id.starts_with(s)),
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
/// and each old amber site once, however many of its members are selected.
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
        if id.starts_with("mine.")
            && let Some((head, _)) = id.rsplit_once('.')
        {
            return head.to_string();
        }
        id.to_string()
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for (kind, id) in &session.blocks.selection {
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
#[allow(clippy::too_many_arguments)]
pub(super) fn nudge(
    ui: &Ui,
    response: &egui::Response,
    input: &egui::InputState,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&crate::map::view::Docs>,
    terrain: Option<&canopy_sim::terrain::Terrain>,
    edits: &mut Vec<crate::tabs::Edit>,
) {
    // Not while a widget has the keyboard (a field typed in, a focused button the arrows
    // walk egui's focus from).
    let typing = ui.ctx().egui_wants_keyboard_input();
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
                session.root, session.blocks.selection
            ));
            edits.push(edit);
        }
        return;
    }
    let cells = if lattice(session, content) {
        2.0
    } else if !shift {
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
            session.blocks.refused = None;
            let commands = move_all(session, content, docs, delta);
            if !commands.is_empty() {
                let mut edit = step(session, "Nudge", commands);
                edit.merge = Some(format!(
                    "nudge {} {:?}",
                    session.root, session.blocks.selection
                ));
                edits.push(edit);
            }
        }
        Err(why) => session.blocks.refused = Some((why, input.time)),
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
    let document = session.path("scenery.json");
    objects
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            session
                .blocks
                .selection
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
    let map_doc = session.path("map.json");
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
    for (kind, id) in session.blocks.selection.clone() {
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
                let definition = content.definition(entity.definition.as_str());
                let building =
                    definition.is_some_and(|d| d.kind == canopy_content::game::Kind::Building);
                if !building {
                    let rotation = (entity.rotation + by).rem_euclid(360.0);
                    commands.push(set(
                        &map_doc,
                        format!("/entities/{index}/rotation"),
                        serde_json::json!(rotation),
                    ));
                    continue;
                }
                // A building turns by quarter turns, kept on the building lattice.
                let rotation = (entity.rotation + quarter).rem_euclid(360.0);
                let (mut x, mut z) = (entity.position.x, entity.position.y);
                if let Some(f) = definition.and_then(|d| d.footprint.as_ref()) {
                    let turned = (rotation / 90.0).round() as i64 % 2 == 1;
                    let (w, d) = if turned {
                        (f.depth, f.width)
                    } else {
                        (f.width, f.depth)
                    };
                    (x, z) = on_lattice(x, z, w, d);
                }
                let why = terrain.as_deref().and_then(|t| {
                    problem(
                        &map,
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
                if let Some(why) = why {
                    refused = Some(why);
                    continue;
                }
                commands.push(set(
                    &map_doc,
                    format!("/entities/{index}/rotation"),
                    serde_json::json!(rotation),
                ));
                if (x, z) != (entity.position.x, entity.position.y) {
                    commands.push(set(
                        &map_doc,
                        format!("/entities/{index}/position"),
                        serde_json::json!({"x": x, "y": z}),
                    ));
                }
            }
            Picked::Object => {
                if let Some((i, o)) = docs.scenery["objects"]
                    .as_array()
                    .and_then(|o| o.iter().enumerate().find(|(_, o)| o["id"] == id.as_str()))
                {
                    let yaw = o["yaw"].as_f64().unwrap_or(0.0);
                    let turned = (yaw + by.to_radians()).rem_euclid(std::f64::consts::TAU);
                    commands.push(set(
                        &session.path("scenery.json"),
                        format!("/objects/{i}/yaw"),
                        serde_json::json!(turned),
                    ));
                    commands.extend(patch::detach(&session.path("scenery.json"), i, o));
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
    session.blocks.refused = refused.map(|why| (why, time));
    for base in &turned_bases {
        commands.extend(bases::put(session, docs, base, "Turn").commands);
    }
    if commands.is_empty() {
        return None;
    }
    let mut edit = step(session, "Turn", commands);
    edit.merge = Some(format!(
        "turn {} {:?}",
        session.root, session.blocks.selection
    ));
    Some(edit)
}
