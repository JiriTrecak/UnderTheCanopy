//! Lock (D175): a locked thing on the map is passed over by a left click, a box and the
//! hover of Select (and by a drag's grab), so a giant tree whose box covers half the view
//! stops getting in the way. A right click still finds it, and its small menu locks and
//! unlocks: one undo step. Scenery keeps its `locked` in `scenery.json`; units, buildings
//! and bases in `map.json` (`locked: true`, absent when unlocked). Starts and cameras do
//! not lock.

use crate::document::Command;
use crate::map::Session;
use crate::map::tools::Picked;
use crate::map::view::{Docs, step};
use crate::tabs::Edit;
use canopy_content::map::UtcMap;
use egui::{Color32, Pos2, Stroke};
use std::collections::HashSet;

/// Whether things of `kind` can be locked.
pub fn lockable(kind: Picked) -> bool {
    matches!(kind, Picked::Object | Picked::Entity | Picked::Base)
}

/// Whether `kind` `id` is locked on `map`.
pub fn is_locked(map: &UtcMap, kind: Picked, id: &str) -> bool {
    match kind {
        Picked::Object => map.authoring.objects.iter().any(|o| o.id == id && o.locked),
        Picked::Entity => map
            .entities
            .iter()
            .any(|e| e.id == id && e.locked == Some(true)),
        Picked::Base => map
            .bases
            .iter()
            .any(|b| b.id == id && b.locked == Some(true)),
        Picked::Start | Picked::Camera => false,
    }
}

/// Everything locked on `map`.
pub fn locked(map: &UtcMap) -> HashSet<(Picked, String)> {
    let objects = map
        .authoring
        .objects
        .iter()
        .filter(|o| o.locked)
        .map(|o| (Picked::Object, o.id.clone()));
    let entities = map
        .entities
        .iter()
        .filter(|e| e.locked == Some(true))
        .map(|e| (Picked::Entity, e.id.clone()));
    let bases = map
        .bases
        .iter()
        .filter(|b| b.locked == Some(true))
        .map(|b| (Picked::Base, b.id.clone()));
    objects.chain(entities).chain(bases).collect()
}

/// The step that locks (or unlocks) `kind` `id`; none when it cannot lock or is gone.
pub fn set(session: &Session, docs: &Docs, kind: Picked, id: &str, lock: bool) -> Option<Edit> {
    let index = |list: &serde_json::Value| {
        list.as_array()?
            .iter()
            .position(|o| o["id"].as_str() == Some(id))
    };
    let (document, pointer) = match kind {
        Picked::Object => (
            session.path(canopy_content::map::package::SCENERY_FILE),
            format!("/objects/{}/locked", index(&docs.scenery["objects"])?),
        ),
        Picked::Entity => (
            session.path(canopy_content::map::package::MAP_FILE),
            format!("/entities/{}/locked", index(&docs.map["entities"])?),
        ),
        Picked::Base => (
            session.path(canopy_content::map::package::MAP_FILE),
            format!("/bases/{}/locked", index(&docs.map["bases"])?),
        ),
        Picked::Start | Picked::Camera => return None,
    };
    // Scenery always says (its files carry `locked: false`); the rest only when locked.
    let command = if lock || kind == Picked::Object {
        Command::Set {
            document,
            pointer,
            value: lock.into(),
            at: None,
        }
    } else {
        Command::Remove { document, pointer }
    };
    Some(step(
        session,
        if lock { "Lock" } else { "Unlock" },
        vec![command],
    ))
}

/// A small padlock beside the pointer at `at`: what the pointer is over is locked.
pub fn mark(painter: &egui::Painter, at: Pos2) {
    let color = Color32::from_rgb(255, 214, 120);
    let body = egui::Rect::from_min_size(at + egui::vec2(12.0, 14.0), egui::vec2(11.0, 8.0));
    painter.rect_filled(body.expand(1.5), 2.0, Color32::from_black_alpha(140));
    painter.rect_filled(body, 1.5, color);
    // The shackle: a half ring over the body.
    let centre = body.center_top();
    let points: Vec<Pos2> = (0..=12)
        .map(|k| {
            let a = std::f32::consts::PI * (1.0 + k as f32 / 12.0);
            centre + egui::vec2(a.cos() * 3.5, a.sin() * 4.0)
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(1.6, color)));
}
