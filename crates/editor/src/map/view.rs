//! The map viewport's camera and picking (the ground under the pointer, the nearest
//! placement), the map's documents as the store holds them ([`Docs`]), and the undo steps
//! the map tools share: a step on the map, a camp placed, what lies in an area removed.
//! The block editor's tools and panel are `crate::world`'s.

use super::tools::{self, Picked};
use super::{Camera, Session};
use crate::document::{Command, Context};
use crate::library::Kind;
use crate::tabs::Edit;
use canopy_content::Content;
use canopy_content::map::package;
use egui::{Pos2, Rect, pos2, vec2};
use glam::{Mat4, Vec3, Vec4};
use serde_json::Value;

/// Vertical field of view of the map camera (radians).
pub const FOV: f32 = 0.8;

/// What the map view asks of the shell this frame.
#[derive(Default)]
pub struct Out {
    /// The viewport's size in physical pixels: the stage draws the scene at this size.
    pub size: Option<[u32; 2]>,
    /// The split view's right pane, the generated world, in physical pixels.
    pub size_generated: Option<[u32; 2]>,
    pub edits: Vec<Edit>,
    /// The map picker's preview was asked for.
    pub preview: bool,
}

/// The camera's view and projection for a viewport of `aspect`.
pub fn matrices(camera: &Camera, ground: f32, aspect: f32) -> (Vec3, Vec3, Mat4) {
    let (eye, target) = camera.eye_target(ground);
    let distance = camera.distance.max(1.0);
    let view = Mat4::look_at_rh(eye, target, Vec3::Y);
    // A forward projection for picking (the renderer's own is reverse-Z; same frustum).
    let aspect = aspect.max(0.1);
    let projection = Mat4::perspective_rh(
        camera.fov_y(aspect),
        aspect,
        distance * 0.02,
        distance * 6.0,
    );
    (eye, target, projection * view)
}

/// The world point under screen point `p` of `rect`, on the map's ground.
pub(crate) fn pick(
    session: &Session,
    view_projection: Mat4,
    eye: Vec3,
    rect: Rect,
    p: Pos2,
) -> Option<Vec3> {
    let map = session.map.as_ref()?;
    let ndc = vec2(
        (p.x - rect.left()) / rect.width() * 2.0 - 1.0,
        1.0 - (p.y - rect.top()) / rect.height() * 2.0,
    );
    let inverse = view_projection.inverse();
    let far = inverse * Vec4::new(ndc.x, ndc.y, 1.0, 1.0);
    let far = far.truncate() / far.w;
    let direction = (far - eye).normalize();
    let size = map.size as f32;
    let above = |p: Vec3| {
        p.y - tools::ground_at(
            map,
            p.x.clamp(-16.0, size + 16.0),
            p.z.clamp(-16.0, size + 16.0),
        )
    };
    let mut t = 0.0;
    let step = 0.5;
    let mut previous = eye;
    for _ in 0..8000 {
        t += step;
        let point = eye + direction * t;
        if above(point) <= 0.0 {
            // Halve towards the crossing.
            let (mut a, mut b) = (previous, point);
            for _ in 0..12 {
                let m = (a + b) * 0.5;
                if above(m) > 0.0 { a = m } else { b = m }
            }
            return Some(b);
        }
        previous = point;
    }
    None
}

/// World → screen point in `rect`.
pub(crate) fn project(view_projection: Mat4, rect: Rect, p: Vec3) -> Option<Pos2> {
    let clip = view_projection * p.extend(1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    Some(pos2(
        rect.left() + (ndc.x + 1.0) / 2.0 * rect.width(),
        rect.top() + (1.0 - ndc.y) / 2.0 * rect.height(),
    ))
}

/// The nearest base, start, entity, object or camera to world (`x`, `z`) within its
/// reach, among what `allowed` lets through.
pub(crate) fn nearest_where(
    session: &Session,
    x: f32,
    z: f32,
    allowed: impl Fn(Picked, &str) -> bool,
) -> Option<(Picked, String)> {
    let map = session.map.as_ref()?;
    let d = |px: f64, pz: f64| (px as f32 - x).powi(2) + (pz as f32 - z).powi(2);
    let mut best: Option<(f32, Picked, String)> = None;
    let mut consider = |dist: f32, kind: Picked, id: String, limit: f32| {
        if dist <= limit * limit && best.as_ref().is_none_or(|b| dist < b.0) && allowed(kind, &id) {
            best = Some((dist, kind, id));
        }
    };
    // A base (D167) by its hall spot or its fruit; its start and fruit are not apart.
    for b in &map.bases {
        let (fx, fz) = b.fruit_at();
        consider(d(b.x, b.z), Picked::Base, b.id.clone(), 10.0);
        consider(d(fx, fz), Picked::Base, b.id.clone(), 10.0);
    }
    let based = |player: u8| map.bases.iter().any(|b| b.player == Some(player));
    for s in map.player_starts.iter().filter(|s| !based(s.player)) {
        consider(d(s.x, s.z), Picked::Start, s.player.to_string(), 10.0);
    }
    for e in map.entities.iter().filter(|e| map.base_of(&e.id).is_none()) {
        consider(
            d(e.position.x, e.position.y),
            Picked::Entity,
            e.id.clone(),
            3.0,
        );
    }
    for o in &map.authoring.objects {
        consider(d(o.x, o.z), Picked::Object, o.id.clone(), 1.5);
    }
    for c in crate::world::cameras::of(map) {
        consider(d(c.x, c.y), Picked::Camera, c.id.clone(), 2.0);
    }
    best.map(|b| (b.1, b.2))
}

/// The commands that delete everything in `items` at once (a camp member takes its whole
/// camp with it), removing from the end of each list so the indices hold.
pub(crate) fn delete_all(
    session: &Session,
    docs: &Docs,
    items: &[(Picked, String)],
) -> Vec<Command> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let (starts, entities, camps, objects) = (
        list(&docs.map["playerStarts"]),
        list(&docs.map["entities"]),
        list(&docs.map["camps"]),
        list(&docs.scenery["objects"]),
    );
    let has = |kind: Picked, id: &str| items.iter().any(|(k, i)| *k == kind && i == id);
    let gone_starts: Vec<usize> = (0..starts.len())
        .filter(|i| {
            starts[*i]["player"]
                .as_u64()
                .is_some_and(|p| has(Picked::Start, &p.to_string()))
        })
        .collect();
    let mut gone_entities: std::collections::BTreeSet<String> = items
        .iter()
        .filter(|(k, _)| *k == Picked::Entity)
        .map(|(_, id)| id.clone())
        .collect();
    let mut gone_camps = Vec::new();
    for (i, camp) in camps.iter().enumerate() {
        let members: Vec<String> = list(&camp["members"])
            .iter()
            .filter_map(|m| m.as_str().map(str::to_string))
            .collect();
        if members.iter().any(|m| gone_entities.contains(m)) {
            gone_entities.extend(members);
            gone_camps.push(i);
        }
    }
    let entity_indices: Vec<usize> = (0..entities.len())
        .filter(|i| {
            entities[*i]["id"]
                .as_str()
                .is_some_and(|id| gone_entities.contains(id))
        })
        .collect();
    let gone_objects: Vec<usize> = (0..objects.len())
        .filter(|i| {
            objects[*i]["id"]
                .as_str()
                .is_some_and(|id| has(Picked::Object, id))
        })
        .collect();
    let map_doc = session.path(canopy_content::map::package::MAP_FILE);
    let remove = |document: &str, array: &str, mut indices: Vec<usize>| {
        indices.sort_unstable_by(|a, b| b.cmp(a));
        indices
            .into_iter()
            .map(|i| Command::Remove {
                document: document.to_string(),
                pointer: format!("/{array}/{i}"),
            })
            .collect::<Vec<_>>()
    };
    let mut commands = remove(&map_doc, "playerStarts", gone_starts);
    commands.extend(remove(&map_doc, "entities", entity_indices));
    commands.extend(remove(&map_doc, "camps", gone_camps));
    commands.extend(remove(
        &session.path(canopy_content::map::package::SCENERY_FILE),
        "objects",
        gone_objects,
    ));
    commands.extend(crate::world::cameras::remove(session, docs, items));
    let bases: Vec<&str> = items
        .iter()
        .filter(|(k, _)| *k == Picked::Base)
        .map(|(_, id)| id.as_str())
        .collect();
    commands.extend(crate::world::bases::remove(session, docs, &bases));
    commands
}

/// Removes what lies within `radius` of world (`x`, `z`) as one step: bases (by their hall
/// spot or fruit), starts, entities (a camp member takes its whole camp) and scenery
/// objects, as `what` names them. What MCP's `map_remove` does.
pub fn remove_area(
    session: &Session,
    docs: &Docs,
    x: f64,
    z: f64,
    radius: f64,
    what: &[&str],
) -> Option<Edit> {
    let inside = |v: &Value, px: &str, pz: &str| {
        let (Some(vx), Some(vz)) = (
            v.pointer(px).and_then(Value::as_f64),
            v.pointer(pz).and_then(Value::as_f64),
        ) else {
            return false;
        };
        (vx - x).powi(2) + (vz - z).powi(2) <= radius * radius
    };
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let (starts, entities, camps, objects) = (
        list(&docs.map["playerStarts"]),
        list(&docs.map["entities"]),
        list(&docs.map["camps"]),
        list(&docs.scenery["objects"]),
    );
    let mut gone_starts: Vec<usize> = Vec::new();
    let mut gone_entities: std::collections::BTreeSet<String> = Default::default();
    let mut gone_camps: Vec<usize> = Vec::new();
    let mut gone_objects: Vec<usize> = Vec::new();
    if what.contains(&"starts") {
        gone_starts = (0..starts.len())
            .filter(|i| inside(&starts[*i], "/x", "/z"))
            .collect();
    }
    if what.contains(&"entities") {
        for e in &entities {
            if inside(e, "/position/x", "/position/y")
                && let Some(id) = e["id"].as_str()
            {
                gone_entities.insert(id.to_string());
            }
        }
        for (i, camp) in camps.iter().enumerate() {
            let members: Vec<String> = list(&camp["members"])
                .iter()
                .filter_map(|m| m.as_str().map(str::to_string))
                .collect();
            if members.iter().any(|m| gone_entities.contains(m)) {
                gone_entities.extend(members);
                gone_camps.push(i);
            }
        }
    }
    if what.contains(&"trees") || what.contains(&"objects") {
        gone_objects = (0..objects.len())
            .filter(|i| inside(&objects[*i], "/x", "/z"))
            .collect();
    }
    let map_doc = session.path(canopy_content::map::package::MAP_FILE);
    let remove = |document: &str, array: &str, mut indices: Vec<usize>| {
        indices.sort_unstable_by(|a, b| b.cmp(a));
        indices
            .into_iter()
            .map(|i| Command::Remove {
                document: document.to_string(),
                pointer: format!("/{array}/{i}"),
            })
            .collect::<Vec<_>>()
    };
    let entity_indices: Vec<usize> = (0..entities.len())
        .filter(|i| {
            entities[*i]["id"]
                .as_str()
                .is_some_and(|id| gone_entities.contains(id))
        })
        .collect();
    let mut commands = remove(&map_doc, "playerStarts", gone_starts);
    commands.extend(remove(&map_doc, "entities", entity_indices));
    commands.extend(remove(&map_doc, "camps", gone_camps));
    commands.extend(remove(
        &session.path(canopy_content::map::package::SCENERY_FILE),
        "objects",
        gone_objects,
    ));
    if what.contains(&"bases")
        && let Some(map) = session.map.as_ref()
    {
        let near = |px: f64, pz: f64| (px - x).powi(2) + (pz - z).powi(2) <= radius * radius;
        let gone: Vec<&str> = map
            .bases
            .iter()
            .filter(|b| {
                let (fx, fz) = b.fruit_at();
                near(b.x, b.z) || near(fx, fz)
            })
            .map(|b| b.id.as_str())
            .collect();
        commands.extend(crate::world::bases::remove(session, docs, &gone));
    }
    (!commands.is_empty()).then(|| step(session, "Remove", commands))
}

/// The map package's JSON documents as the store holds them.
pub struct Docs {
    pub map: Value,
    pub scenery: Value,
    /// Its package.json: name, description.
    pub package: Value,
    /// Whether it has a details.json (the first details laid create it).
    pub details: bool,
    /// Whether it has a patches.json (the first patch creates it, D169).
    pub patches: bool,
    /// Its mission script (`mission.lua`) as the store holds it, when it has one.
    pub script: Option<String>,
}

impl Docs {
    /// The files the documents come from.
    const FILES: [&str; 6] = [
        package::MAP_FILE,
        package::SCENERY_FILE,
        "package.json",
        package::DETAILS_FILE,
        package::PATCHES_FILE,
        package::MISSION_SCRIPT,
    ];

    /// What the documents of the map at `root` are as of now: each file's revision and
    /// the store's structure (a view keeps its copy while it stays the same: scenery
    /// holds tens of thousands of objects, and a clone a frame costs milliseconds).
    pub fn key(store: &mut crate::document::Store, root: &str) -> Vec<u64> {
        let mut key: Vec<u64> = Self::FILES
            .iter()
            .map(|file| {
                let path = format!("{root}/{file}");
                let _ = store.get(&path);
                store.revision(&path)
            })
            .collect();
        key.push(store.structure());
        key
    }

    /// The documents of the map at `root` as `store` holds them; none without its map
    /// and scenery.
    pub fn read(store: &mut crate::document::Store, root: &str) -> Option<Docs> {
        let mut get = |file: &str| store.value(&format!("{root}/{file}"));
        Some(Docs {
            map: get(package::MAP_FILE)?,
            scenery: get(package::SCENERY_FILE)?,
            package: get("package.json").unwrap_or_default(),
            details: get(package::DETAILS_FILE).is_some(),
            patches: get(package::PATCHES_FILE).is_some(),
            script: get(package::MISSION_SCRIPT).and_then(|v| v.as_str().map(str::to_string)),
        })
    }
}

pub(crate) fn step(session: &Session, label: &str, commands: Vec<Command>) -> Edit {
    Edit {
        label: label.to_string(),
        context: Context {
            editor: Kind::Maps,
            document: session.path(canopy_content::map::package::MAP_FILE),
            pointer: None,
        },
        commands,
        merge: None,
    }
}

/// A creep camp placed at world (`x`, `z`), as the view's click and MCP place it: the
/// session's chosen composition, or one picked for the tier. (Bases have their own:
/// `crate::world::bases`.)
pub fn place_camp(
    session: &mut Session,
    content: &Content,
    docs: &Docs,
    x: f64,
    z: f64,
) -> Result<Edit, String> {
    let Some(map) = session.map.as_ref() else {
        return Err("the map is not loaded".into());
    };
    let map_doc = session.path(canopy_content::map::package::MAP_FILE);
    let entities = docs.map["entities"].as_array().map_or(0, Vec::len);
    let insert = |pointer: &str, index: usize, value: Value| Command::Insert {
        document: map_doc.clone(),
        pointer: pointer.into(),
        index,
        value,
    };
    let (members, camp) = match &session.tools.camp {
        Some(c) => tools::camp_of(map, content, x, z, c.tier, &c.members()),
        None => tools::camp(map, content, x, z, session.tools.tier),
    };
    if members.is_empty() {
        return Err("the content has no creeps for camps".into());
    }
    let camps = docs.map["camps"].as_array().map_or(0, Vec::len);
    let mut commands: Vec<Command> = members
        .into_iter()
        .enumerate()
        .map(|(k, m)| insert("/entities", entities + k, m))
        .collect();
    commands.push(insert("/camps", camps, camp));
    Ok(step(
        session,
        &format!("Place a {} camp", session.tools.tier.name()),
        commands,
    ))
}

/// The viewport camera's controls: right or middle drag pans, Alt-drag turns, scroll
/// zooms, arrows move (when `arrows`: a selection takes them to nudge itself); the focus
/// stays over the map.
pub(crate) fn navigate(
    input: &egui::InputState,
    response: &egui::Response,
    rect: Rect,
    camera: &mut Camera,
    map_size: u32,
    arrows: bool,
) {
    if response.dragged_by(egui::PointerButton::Secondary)
        || response.dragged_by(egui::PointerButton::Middle)
    {
        let d = response.drag_delta();
        let k = camera.distance / rect.height().max(1.0) * 1.6;
        let (s, c) = camera.yaw.sin_cos();
        if input.modifiers.alt {
            camera.yaw -= d.x * 0.01;
            camera.pitch = (camera.pitch + d.y * 0.005).clamp(0.35, 1.5);
        } else {
            camera.focus[0] -= (d.x * c + d.y * s) * k;
            camera.focus[1] -= (-d.x * s + d.y * c) * k;
        }
    }
    if response.hovered() {
        let scroll = input.smooth_scroll_delta.y;
        if scroll != 0.0 {
            camera.distance =
                (camera.distance * (-scroll * 0.002).exp()).clamp(15.0, map_size as f32 * 1.6);
        }
        let speed = camera.distance * input.stable_dt * 0.9;
        let (s, c) = camera.yaw.sin_cos();
        let typing = response.ctx.egui_wants_keyboard_input();
        for (key, dx, dz) in [
            (egui::Key::ArrowLeft, -1.0, 0.0),
            (egui::Key::ArrowRight, 1.0, 0.0),
            (egui::Key::ArrowUp, 0.0, -1.0),
            (egui::Key::ArrowDown, 0.0, 1.0),
        ] {
            if arrows && input.key_down(key) && !typing {
                camera.focus[0] += (dx * c + dz * s) * speed;
                camera.focus[1] += (-dx * s + dz * c) * speed;
                // It glides while the key is held: the next frame at once.
                response.ctx.request_repaint();
            }
        }
    }
    let size = map_size as f32;
    camera.focus = [
        camera.focus[0].clamp(0.0, size),
        camera.focus[1].clamp(0.0, size),
    ];
}
