//! Bases in the block editor and MCP (D167): a main base or an expansion placed as one
//! object — hall spot, fruit, gnaw spots and decal — locked to the building lattice,
//! turned in eighths, moved, turned and deleted whole, its player, fruit kind, Nectar and
//! decal set in its panel.

use super::Session;
use crate::document::Command;
use crate::map::view::{Docs, step};
use crate::tabs::Edit;
use canopy_content::{
    Content,
    map::{
        UtcMap,
        bases::{self, Base, BaseDecal, BaseKind, FRUIT_SITE, HALL_SPOT, Turn},
    },
};
use canopy_render::environment::DetailSet;
use egui::{Color32, Pos2, Stroke as Line};
use glam::{Vec2, Vec3};
use serde_json::{Value, json};

/// What a new base is to be: everything else takes its default.
#[derive(Debug, Clone)]
pub struct Spec {
    pub kind: BaseKind,
    /// A main base's player; the next free one when absent.
    pub player: Option<u8>,
    /// Where the pointer is: the hall spot's middle snaps to the lattice.
    pub x: f64,
    pub z: f64,
    /// Which side the fruit sits on; towards the map's middle when absent.
    pub turn: Option<Turn>,
    /// The fruit kind; the content's first when absent.
    pub fruit: Option<String>,
    pub nectar: Option<u32>,
    /// `Some(None)` for no decal; the biome's first base decal when absent.
    pub decal: Option<Option<BaseDecal>>,
}

/// The turn that puts a hall's fruit towards the middle of the map from (`x`, `z`).
pub fn towards_middle(map: &UtcMap, x: f64, z: f64) -> Turn {
    towards_middle_of(map.size, x, z)
}

/// [`towards_middle`] on a map of `size` cells.
pub fn towards_middle_of(size: u32, x: f64, z: f64) -> Turn {
    let middle = f64::from(size) / 2.0;
    let angle = (middle - x).atan2(-(middle - z)); // clockwise from north (z = 0)
    let eighth = (angle / std::f64::consts::FRAC_PI_4).round() as i64;
    Turn::from_index(eighth.rem_euclid(8) as usize)
}

/// The first piece of the biome's first set of base decals (`bases: true`), if any.
pub fn default_decal(sets: &[DetailSet]) -> Option<BaseDecal> {
    let set = sets.iter().find(|s| s.bases)?;
    Some(BaseDecal {
        set: set.id.clone(),
        piece: set.pieces.first()?.name.clone(),
    })
}

/// Every base decal the biome offers: (set, piece).
pub fn decals(sets: &[DetailSet]) -> Vec<BaseDecal> {
    sets.iter()
        .filter(|s| s.bases)
        .flat_map(|s| {
            s.pieces.iter().map(|p| BaseDecal {
                set: s.id.clone(),
                piece: p.name.clone(),
            })
        })
        .collect()
}

/// The lowest player without a main base or a start.
pub fn next_player(map: &UtcMap) -> Option<u8> {
    (1..=bases::MOST_MAIN_BASES as u8).find(|n| {
        !map.bases.iter().any(|b| b.player == Some(*n))
            && !map.player_starts.iter().any(|s| s.player == *n)
    })
}

/// A fresh base id: `base.<n>`, the lowest free.
fn fresh_id(map: &UtcMap) -> String {
    (1..)
        .map(|n| format!("base.{n}"))
        .find(|id| map.base_of(id).is_none() && !map.entities.iter().any(|e| &e.id == id))
        .expect("an id")
}

/// The base `spec` makes on `map`, with every default filled in. A main base whose
/// player already has one keeps that base's id, fruit, Nectar and decal (it moves).
pub fn build(
    map: &UtcMap,
    content: &Content,
    spec: &Spec,
    sets: &[DetailSet],
) -> Result<Base, String> {
    let (x, z) = bases::snap(spec.x, spec.z);
    let player = match spec.kind {
        BaseKind::Main => Some(match spec.player {
            Some(p) if (1..=bases::MOST_MAIN_BASES as u8).contains(&p) => p,
            Some(p) => {
                return Err(format!("No player {p}: 1 to {}", bases::MOST_MAIN_BASES));
            }
            None => next_player(map).ok_or("A map has 32 main bases at most.")?,
        }),
        BaseKind::Expansion => None,
    };
    let own = player.and_then(|p| map.bases.iter().find(|b| b.player == Some(p)));
    let fruit = match &spec.fruit {
        Some(f) => {
            let d = content
                .definition(f)
                .ok_or_else(|| format!("No fruit kind {f}"))?;
            if !bases::fruit_site(d) {
                return Err(format!("{f} is no fruit kind"));
            }
            d.id.clone()
        }
        None => match own {
            Some(b) => b.fruit.clone(),
            None => bases::fruit_kinds(content)
                .first()
                .map(|d| d.id.clone())
                .ok_or("The content has no fruit kind")?,
        },
    };
    Ok(Base {
        id: own.map_or_else(|| fresh_id(map), |b| b.id.clone()),
        kind: spec.kind,
        player,
        x,
        z,
        turn: spec.turn.unwrap_or_else(|| towards_middle(map, x, z)),
        fruit,
        nectar: spec.nectar.or(own.and_then(|b| b.nectar)),
        decal: match &spec.decal {
            Some(decal) => decal.clone(),
            None => match own {
                Some(b) => b.decal.clone(),
                None => default_decal(sets),
            },
        },
        locked: None,
        team: None,
    })
}

/// Why `base` may not stand on `map` as the game checks it (its start's room for a main
/// base, then the base's own rules), itself and its fruit left out of what is there.
pub fn problem(
    map: &UtcMap,
    content: &Content,
    terrain: &canopy_sim::terrain::Terrain,
    base: &Base,
) -> Option<String> {
    if let Some(start) = base.start()
        && let Err(why) = canopy_sim::mapcheck::start_problem(map, content, terrain, &start)
    {
        return Some(why);
    }
    let crowded = map.bases.iter().any(|b| {
        b.id != base.id && (b.x - base.x).abs() < HALL_SPOT && (b.z - base.z).abs() < HALL_SPOT
    });
    if crowded {
        return Some("Overlaps another base".into());
    }
    let others: Vec<_> = map
        .entities
        .iter()
        .filter(|e| e.id != base.id)
        .cloned()
        .collect();
    let bases: Vec<Base> = map
        .bases
        .iter()
        .filter(|b| b.id != base.id)
        .cloned()
        .collect();
    canopy_sim::mapcheck::base_problem_among(map, content, terrain, base, &others, &bases)
        .err()
        .map(|why| {
            why.split_once(": ")
                .map_or(why.clone(), |(_, w)| w.to_string())
        })
}

/// The JSON of a base as map.json holds it.
pub fn json_of(base: &Base) -> Value {
    serde_json::to_value(base).expect("bases serialise")
}

/// Where base `id` stands in map.json's `bases`.
fn index_of(docs: &Docs, id: &str) -> Option<usize> {
    docs.map["bases"]
        .as_array()?
        .iter()
        .position(|b| b["id"] == id)
}

/// The step that puts `base` on the map: in place of the base with its id, or added.
pub fn put(session: &Session, docs: &Docs, base: &Base, label: &str) -> Edit {
    let map_doc = session.path(canopy_content::map::package::MAP_FILE);
    let command = match (index_of(docs, &base.id), docs.map["bases"].as_array()) {
        (Some(i), _) => Command::Set {
            document: map_doc,
            pointer: format!("/bases/{i}"),
            value: json_of(base),
            at: None,
        },
        (None, Some(list)) => Command::Insert {
            document: map_doc,
            pointer: "/bases".into(),
            index: list.len(),
            value: json_of(base),
        },
        (None, None) => Command::Set {
            document: map_doc,
            pointer: "/bases".into(),
            value: json!([json_of(base)]),
            at: None,
        },
    };
    step(session, label, vec![command])
}

/// The commands that take the bases `ids` away, from the end so the indices hold.
pub fn remove(session: &Session, docs: &Docs, ids: &[&str]) -> Vec<Command> {
    let mut indices: Vec<usize> = ids.iter().filter_map(|id| index_of(docs, id)).collect();
    indices.sort_unstable_by(|a, b| b.cmp(a));
    indices.dedup();
    indices
        .into_iter()
        .map(|i| Command::Remove {
            document: session.path(canopy_content::map::package::MAP_FILE),
            pointer: format!("/bases/{i}"),
        })
        .collect()
}

/// The commands that move base `id` by whole blocks.
pub fn shift(session: &Session, docs: &Docs, id: &str, delta: (f64, f64)) -> Vec<Command> {
    let Some(i) = index_of(docs, id) else {
        return Vec::new();
    };
    let b = &docs.map["bases"][i];
    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
    let map_doc = session.path(canopy_content::map::package::MAP_FILE);
    vec![
        Command::Set {
            document: map_doc.clone(),
            pointer: format!("/bases/{i}/x"),
            value: (f(&b["x"]) + delta.0).into(),
            at: None,
        },
        Command::Set {
            document: map_doc,
            pointer: format!("/bases/{i}/z"),
            value: (f(&b["z"]) + delta.1).into(),
            at: None,
        },
    ]
}

/// Base `id` turned by `eighths` (its fruit round its hall spot).
pub fn turned(map: &UtcMap, id: &str, eighths: i32) -> Option<Base> {
    let mut base = map.base_of(id)?.clone();
    base.turn = base.turn.turned(eighths);
    Some(base)
}

/// Draws `base` on the ground: its hall spot, its fruit's disc, its gnaw spots and its
/// decal's outline, in `color`.
pub fn draw(
    painter: &egui::Painter,
    to_screen: &dyn Fn(Vec3) -> Option<Pos2>,
    ground: &dyn Fn(f32, f32) -> f32,
    content: &Content,
    base: &Base,
    color: Color32,
) {
    let on_ground = |x: f32, z: f32| to_screen(Vec3::new(x, ground(x, z) + 0.15, z));
    let line = |points: Vec<Pos2>, width: f32, color: Color32| {
        if points.len() > 1 {
            painter.add(egui::Shape::line(points, Line::new(width, color)));
        }
    };
    let ring = |cx: f32, cz: f32, r: f32| -> Vec<Pos2> {
        (0..=48)
            .filter_map(|k| {
                let p = Vec2::new(cx, cz)
                    + Vec2::from_angle(k as f32 / 48.0 * std::f32::consts::TAU) * r;
                on_ground(p.x, p.y)
            })
            .collect()
    };
    let (x, z) = (base.x as f32, base.z as f32);
    // The decal under the hall spot, faint.
    if base.decal.is_some() {
        line(
            ring(x, z, bases::DECAL_SIZE as f32 / 2.0),
            1.0,
            color.gamma_multiply(0.5),
        );
    }
    // The hall spot.
    let h = HALL_SPOT as f32 / 2.0;
    let corners = [(-h, -h), (h, -h), (h, h), (-h, h), (-h, -h)];
    let mut square = Vec::new();
    for pair in corners.windows(2) {
        for k in 0..10 {
            let t = k as f32 / 10.0;
            square.extend(on_ground(
                x + pair[0].0 + (pair[1].0 - pair[0].0) * t,
                z + pair[0].1 + (pair[1].1 - pair[0].1) * t,
            ));
        }
    }
    square.extend(square.first().copied());
    line(square, 2.0, color);
    // The fruit's disc and a line from the hall to it.
    let (fx, fz) = base.fruit_at();
    let (fx, fz) = (fx as f32, fz as f32);
    line(ring(fx, fz, FRUIT_SITE as f32 / 2.0), 2.0, color);
    line(
        [on_ground(x, z), on_ground(fx, fz)]
            .into_iter()
            .flatten()
            .collect(),
        1.0,
        color.gamma_multiply(0.6),
    );
    // The gnaw spots: filled dots, the front ones larger.
    if let Some(h) = content
        .definition(base.fruit.as_str())
        .and_then(|d| d.harvesting.as_ref())
    {
        let fastest = h.spots.iter().map(|s| s.work_ticks).min().unwrap_or(0);
        for spot in &h.spots {
            let (dx, dz) = spot.turned(base.turn.fruit_rotation());
            if let Some(p) = on_ground(fx + dx as f32, fz + dz as f32) {
                let r = if spot.work_ticks == fastest { 5.0 } else { 3.5 };
                painter.circle_filled(p, r, color);
            }
        }
    }
    // A main base's player, over its hall spot.
    if let (Some(player), Some(p)) = (base.player, on_ground(x, z)) {
        painter.text(
            p,
            egui::Align2::CENTER_CENTER,
            format!("P{player}"),
            egui::FontId::proportional(16.0),
            color,
        );
    }
}

const MUTED: Color32 = Color32::from_rgb(150, 150, 160);
const TEXT: Color32 = Color32::from_rgb(230, 230, 235);

fn label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text).size(11.5).color(MUTED));
}

/// The turns as the panels name them.
const TURNS: [(Turn, &str); 8] = [
    (Turn::N, "N"),
    (Turn::Ne, "NE"),
    (Turn::E, "E"),
    (Turn::Se, "SE"),
    (Turn::S, "S"),
    (Turn::Sw, "SW"),
    (Turn::W, "W"),
    (Turn::Nw, "NW"),
];

/// Place's settings for a base: the side of the hall its fruit takes (towards the middle
/// unless one is chosen; Q and E turn it).
pub fn place_settings(ui: &mut egui::Ui, session: &mut Session) {
    label(ui, "Fruit side (Q, E turn it)");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        if ui
            .selectable_label(session.tools.turn.is_none(), "Middle")
            .on_hover_text("Towards the map's middle")
            .clicked()
        {
            session.tools.turn = None;
        }
        for (turn, name) in TURNS {
            if ui
                .selectable_label(session.tools.turn == Some(turn), name)
                .clicked()
            {
                session.tools.turn = Some(turn);
            }
        }
    });
}

/// How far (`x`, `z`) lies from the playable area's nearer side across and its nearer
/// side down, named ("Top 34.5 m · Right 29.5 m"), so mirrored bases can be matched.
pub fn edges(area: canopy_content::map::Playable, x: f64, z: f64) -> String {
    let (left, top) = (x - f64::from(area.x), z - f64::from(area.z));
    let (right, bottom) = (
        f64::from(area.x + area.width) - x,
        f64::from(area.z + area.height) - z,
    );
    let (down, down_name) = if top <= bottom {
        (top, "Top")
    } else {
        (bottom, "Bottom")
    };
    let (across, across_name) = if left <= right {
        (left, "Left")
    } else {
        (right, "Right")
    };
    format!("{down_name} {down:.1} m · {across_name} {across:.1} m")
}

/// The selected base's panel: kind and player, fruit kind, Nectar, decal and turn; each
/// change one undo step.
pub fn panel(
    ui: &mut egui::Ui,
    session: &mut Session,
    content: &Content,
    docs: Option<&Docs>,
    id: &str,
    edits: &mut Vec<Edit>,
) {
    let Some(map) = session.map.clone() else {
        return;
    };
    let Some(base) = map.base_of(id).cloned() else {
        return;
    };
    let title = match base.player {
        Some(p) => format!("Main base P{p}"),
        None => "Expansion".into(),
    };
    ui.label(egui::RichText::new(title).size(15.0).color(TEXT).strong());
    let mut changed = base.clone();
    // Main base or expansion; a main base's player.
    label(ui, "Kind");
    ui.horizontal(|ui| {
        if ui
            .selectable_label(base.kind == BaseKind::Main, "Main base")
            .clicked()
            && base.kind != BaseKind::Main
        {
            changed.kind = BaseKind::Main;
            changed.player = next_player(&map);
        }
        if ui
            .selectable_label(base.kind == BaseKind::Expansion, "Expansion")
            .clicked()
        {
            changed.kind = BaseKind::Expansion;
            changed.player = None;
        }
    });
    if base.kind == BaseKind::Main {
        label(ui, "Player");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for p in 1..=bases::MOST_MAIN_BASES as u8 {
                if ui
                    .selectable_label(base.player == Some(p), format!("P{p}"))
                    .clicked()
                {
                    changed.player = Some(p);
                }
            }
        });
    }
    // The fruit kind.
    label(ui, "Fruit");
    let kinds = bases::fruit_kinds(content);
    let name_of = |id: &str| {
        content
            .definition(id)
            .map_or(id.to_string(), |d| d.name.clone())
    };
    let items: Vec<(String, String, Option<String>)> = kinds
        .iter()
        .map(|d| (d.id.to_string(), name_of(d.id.as_str()), None))
        .collect();
    let palette = &mut session.blocks.caches.palette;
    let fruit = base.fruit.to_string();
    if let Some(chosen) =
        super::gallery::picture_dropdown(ui, "Fruit", &fruit, &items, |ui, r, id| {
            let icon = content
                .definition(id.as_str())
                .map(|d| format!("{}/image.png", d.icon.as_str()));
            let texture = icon.and_then(|e| palette.icon(ui.ctx(), &e));
            if !super::gallery::image(ui, r, texture) {
                super::gallery::sign(ui, r, crate::icons::Icon::Place);
            }
        })
        && let Some(d) = kinds.iter().find(|d| d.id.as_str() == chosen)
    {
        changed.fruit = d.id.clone();
    }
    // Nectar: the kind's yield unless set.
    let default = content
        .definition(base.fruit.as_str())
        .and_then(|d| d.resource_yield)
        .unwrap_or(0);
    label(ui, "Nectar");
    let mut nectar = base.nectar.unwrap_or(default);
    ui.horizontal(|ui| {
        let drag = ui.add(
            egui::DragValue::new(&mut nectar)
                .range(100..=default.max(100))
                .speed(50.0),
        );
        if drag.drag_stopped() || (drag.changed() && !drag.dragged()) {
            changed.nectar = (nectar != default).then_some(nectar);
        }
        if base.nectar.is_some() && ui.small_button("Default").clicked() {
            changed.nectar = None;
        }
    });
    // The decal under the hall spot.
    label(ui, "Decal");
    let sets = super::detail::sets(session)
        .map(|s| s.light.biome.details.clone())
        .unwrap_or_default();
    let shown = |d: &Option<BaseDecal>| match d {
        Some(d) => format!("{} · {}", d.set, d.piece),
        None => "None".into(),
    };
    let mut items: Vec<(Option<BaseDecal>, String, Option<String>)> =
        vec![(None, "None".into(), None)];
    items.extend(decals(&sets).into_iter().map(|d| {
        let name = d.piece.replace('-', " ");
        let hover = shown(&Some(d.clone()));
        (Some(d), name, Some(hover))
    }));
    let palette = &mut session.blocks.caches.palette;
    if let Some(chosen) =
        super::gallery::picture_dropdown(ui, "Decal", &base.decal, &items, |ui, r, d| {
            let piece = d.as_ref().and_then(|d| {
                let s = sets.iter().position(|s| s.id == d.set)?;
                let (i, _) = sets[s].piece(&d.piece)?;
                Some(super::palette::Choice::Piece(s as u8, i as u16))
            });
            match piece {
                Some(choice) => super::strip::picture(ui, palette, r, choice),
                None => super::gallery::sign(ui, r, crate::icons::Icon::Eraser),
            }
        })
    {
        changed.decal = chosen;
    }
    // Which side the fruit sits on.
    label(ui, "Fruit side (Q, E turn it)");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for (turn, name) in TURNS {
            if ui.selectable_label(base.turn == turn, name).clicked() {
                changed.turn = turn;
            }
        }
    });
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new(format!("Hall spot {} , {}", base.x, base.z))
            .size(11.5)
            .color(MUTED),
    );
    ui.label(
        egui::RichText::new(edges(map.playable_area(), base.x, base.z))
            .size(11.5)
            .color(MUTED),
    );
    if changed != base
        && let Some(docs) = docs
    {
        edits.push(put(session, docs, &changed, "Change base"));
    }
}
