//! The atmosphere workbench (M7, D124): an atmosphere seen on any map at any hour, alone,
//! at four hours or against another (its saved self, another atmosphere, a reference
//! picture); its light over the day authored as moods on a timeline; its fields by
//! section; scopes, an eyedropper and a fit that matches a reference.

use super::scopes::{self, Knobs, Stats};
use crate::document::{Command, Context};
use crate::library::Kind;
use crate::stage::{Pane, Readback, SceneLight};
use crate::tabs::Edit;
use crate::theme::*;
use canopy_render::environment::{
    Daylight, DaylightChoice, LightingConfig, MOODS, Weather, hours_between, wrap_hour,
};
use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use glam::Vec3;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How the stage shows the atmosphere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// One picture at the hour.
    #[default]
    One,
    /// Its four moods side by side.
    Hours,
    /// Against something else (A/B).
    Compare,
}

/// What the A/B layout puts beside it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Against {
    /// The atmosphere as saved (before and after).
    #[default]
    Saved,
    /// Another atmosphere.
    Atmosphere(String),
    /// The reference picture.
    Reference,
}

/// A picture to match.
pub struct Reference {
    pub file: PathBuf,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub stats: Stats,
    texture: Option<egui::TextureHandle>,
}

/// A colour the eyedropper fills: a key's colour, or a `#rrggbb` field.
#[derive(Debug, Clone, PartialEq)]
pub enum Slot {
    Key(usize, &'static str),
    Field(&'static str),
}

/// A timeline drag under way: which key, which part, and the keys as they were.
#[derive(Debug, Clone)]
struct Drag {
    key: usize,
    part: Part,
    grab: f32,
    keys: Vec<Value>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Start,
    End,
    Body,
    Playhead,
}

/// One open atmosphere's workbench.
pub struct Session {
    pub document: String,
    /// The map it is seen on (a map package's folder).
    pub stage: Option<String>,
    pub layout: Layout,
    pub against: Against,
    pub hour: f32,
    pub playing: bool,
    last_tick: Option<Instant>,
    pub key: Option<usize>,
    drag: Option<Drag>,
    pub reference: Option<Reference>,
    pub picking: Option<Slot>,
    /// Steps of the fit left, and the knobs it moves.
    fit: Option<(usize, Knobs)>,
    pub stats: Option<Stats>,
    /// The look of each document shown, by what decides it.
    lights: Vec<(u64, Arc<SceneLight>)>,
    sources: Option<(usize, canopy_render::look::Sources)>,
    lighting: Option<Result<LightingConfig, String>>,
    /// What was last read back, so the scopes follow changes.
    read_key: Option<u64>,
    read_at: Option<Instant>,
    pub error: Option<String>,
    /// Sections shown open.
    pub(super) open: Vec<&'static str>,
    /// The map the camera was last framed on.
    framed: Option<String>,
    /// The camera it is seen through: the game's RTS view or its third-person view, and
    /// whether the map's camera is still to be set to it.
    pub camera: StageCamera,
    pub(crate) reframe: bool,
}

/// The game's two views of a map, as the stage shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StageCamera {
    /// From above at the game's pitch, lens and normal zoom.
    #[default]
    Rts,
    /// Behind and a little above a unit, looking along the ground towards the horizon:
    /// the forest beyond the map, its canopy and the sunbeams show.
    ThirdPerson,
}

impl StageCamera {
    /// The map camera over `focus` looking along `yaw`.
    fn camera(self, focus: [f32; 2], yaw: f32) -> crate::map::Camera {
        use canopy_render::camera::{GAME_PITCH_DEGREES, game_distance, game_fov_degrees};
        match self {
            Self::Rts => crate::map::Camera {
                focus,
                distance: game_distance(),
                yaw,
                pitch: GAME_PITCH_DEGREES.to_radians(),
                lens: Some(game_fov_degrees()),
                close: false,
            },
            Self::ThirdPerson => crate::map::Camera {
                focus,
                distance: 9.0,
                yaw,
                pitch: GAME_PITCH_DEGREES.to_radians(),
                lens: Some(55.0),
                // The stage asks for the close aim (`Request::close`): the map's own
                // camera stays an orbit for the map editor.
                close: false,
            },
        }
    }
}

impl Session {
    pub fn new(document: &str) -> Self {
        Self {
            document: document.to_string(),
            stage: None,
            layout: Layout::One,
            against: Against::Saved,
            hour: 12.0,
            playing: false,
            last_tick: None,
            key: None,
            drag: None,
            reference: None,
            picking: None,
            fit: None,
            stats: None,
            lights: Vec::new(),
            sources: None,
            lighting: None,
            read_key: None,
            read_at: None,
            error: None,
            open: vec!["Light"],
            framed: None,
            camera: StageCamera::Rts,
            reframe: false,
        }
    }
}

/// What the workbench asks of the shell this frame: the stage map's scene drawn in these
/// panes, each `size`.
pub struct Request {
    pub stage: String,
    pub size: [u32; 2],
    pub panes: Vec<Pane>,
    pub read: bool,
    /// Seen through the game's third-person aim (`crate::map::Camera::close`).
    pub close: bool,
}

/// What the workbench sees.
pub struct View<'a> {
    pub content: Option<&'a canopy_content::Content>,
    pub maps: &'a mut HashMap<String, crate::map::Session>,
    /// The package folder.
    pub root: Option<&'a Path>,
    /// Every map: (package folder, name).
    pub map_list: &'a [(String, String)],
    pub scene_texture: Option<egui::TextureId>,
    pub pane_textures: &'a [egui::TextureId],
    pub readback: Option<&'a Readback>,
}

pub struct Out {
    pub edits: Vec<Edit>,
    pub request: Option<Request>,
    /// An element to open (a new atmosphere).
    pub open: Option<String>,
}

/// The document `raw` with the atmosphere it derives from merged under it.
pub fn resolved(raw: &Value, content: Option<&canopy_content::Content>) -> Value {
    let Some(base) = raw.get("base").and_then(Value::as_str) else {
        return raw.clone();
    };
    let mut document = content
        .and_then(|c| c.atmospheres.get(base))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mut top = raw.clone();
    if let Some(o) = top.as_object_mut() {
        o.remove("base");
    }
    canopy_content::package::layer::merge(&mut document, &top);
    document
}

fn hash(value: &Value, extra: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.to_string().hash(&mut h);
    extra.hash(&mut h);
    h.finish()
}

/// The commands that set `pointer` of the raw document to `value`, creating the objects
/// on the way that it lacks (a derived atmosphere holds only its differences).
pub fn set_commands(document: &str, raw: &Value, pointer: &str, value: Value) -> Vec<Command> {
    let parts: Vec<&str> = pointer.trim_start_matches('/').split('/').collect();
    for depth in 1..parts.len() {
        let prefix = format!("/{}", parts[..depth].join("/"));
        if raw.pointer(&prefix).is_none() {
            let mut nested = value;
            for part in parts[depth..].iter().rev() {
                nested = json!({ *part: nested });
            }
            return vec![Command::Set {
                document: document.into(),
                pointer: prefix,
                value: nested,
                at: None,
            }];
        }
    }
    vec![Command::Set {
        document: document.into(),
        pointer: pointer.into(),
        value,
        at: None,
    }]
}

fn edit(document: &str, label: &str, pointer: &str, commands: Vec<Command>, merge: bool) -> Edit {
    Edit {
        label: label.into(),
        context: Context {
            editor: Kind::Atmospheres,
            document: document.into(),
            pointer: Some(pointer.into()),
        },
        commands,
        merge: merge.then(|| format!("{document}{pointer}")),
    }
}

fn number(v: &Value, pointer: &str) -> Option<f64> {
    v.pointer(pointer).and_then(Value::as_f64)
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let h = text.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

fn rgb_of(v: &Value) -> [u8; 3] {
    let c = |i: usize| {
        v.get(i)
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .clamp(0.0, 255.0) as u8
    };
    [c(0), c(1), c(2)]
}

/// The stage's lighting configuration, from the data folder over the package.
fn lighting<'a>(session: &'a mut Session, root: Option<&Path>) -> Option<&'a LightingConfig> {
    if session.lighting.is_none() {
        let data = root.and_then(Path::parent)?;
        session.lighting = Some(LightingConfig::load(data).map_err(|e| e.to_string()));
    }
    session.lighting.as_ref()?.as_ref().ok()
}

/// The look of `document` (a resolved atmosphere) on biome `biome`, cached.
fn scene_light(
    session: &mut Session,
    view: &View,
    biome: &str,
    document: &Value,
) -> Result<Arc<SceneLight>, String> {
    let key = hash(document, biome);
    if let Some((_, light)) = session.lights.iter().find(|(k, _)| *k == key) {
        return Ok(light.clone());
    }
    let content = view.content.ok_or("waiting for the check")?;
    let data = view
        .root
        .and_then(Path::parent)
        .ok_or("no data folder")?
        .to_path_buf();
    let lighting = lighting(session, view.root)
        .cloned()
        .ok_or("config/lighting.json could not be read")?;
    let source = content as *const _ as usize;
    if session.sources.as_ref().is_none_or(|(s, _)| *s != source) {
        let mut sources = canopy_render::look::Sources::base(&data);
        sources.biomes.extend(content.biomes.clone());
        for (id, doc) in &content.atmospheres {
            let file = content.files.get(id).cloned().unwrap_or_else(|| id.clone());
            sources.atmospheres.insert(id.clone(), (file, doc.clone()));
        }
        session.sources = Some((source, sources));
        session.lights.clear();
    }
    let (_, sources) = session.sources.as_mut().expect("just set");
    const SHOWN: &str = "atmosphere.@workbench";
    sources
        .atmospheres
        .insert(SHOWN.into(), ("the workbench".into(), document.clone()));
    let biome = canopy_render::look::load(sources, biome, Some(SHOWN), None, &lighting)
        .map_err(|e| e.message)?;
    let light = Arc::new(SceneLight { lighting, biome });
    session.lights.push((key, light.clone()));
    if session.lights.len() > 8 {
        session.lights.remove(0);
    }
    Ok(light)
}

fn weather_of(document: &Value) -> Weather {
    let kind = document
        .get("weather")
        .and_then(|w| serde_json::from_value::<canopy_content::map::WeatherKind>(w.clone()).ok());
    canopy_scene::weather_kind(kind)
}

/// The atmosphere's own keys, or none when it names a shared profile.
fn own_keys(document: &Value) -> Option<Vec<Value>> {
    document
        .pointer("/daylight/keys")
        .and_then(Value::as_array)
        .cloned()
}

/// Its daylight as the renderer reads it.
fn daylight(document: &Value, lighting: Option<&LightingConfig>) -> Option<Daylight> {
    let choice: DaylightChoice = serde_json::from_value(document.get("daylight")?.clone()).ok()?;
    match choice {
        DaylightChoice::Own(own) => Some(own),
        DaylightChoice::Profile(name) => lighting?.daylight.get(&name).cloned(),
    }
}

/// A key of `daylight` at `hour` as JSON: its sampled light, named `mood`.
fn key_at(
    daylight: &Daylight,
    lighting: &LightingConfig,
    hour: f32,
    mood: Option<&str>,
    until: Option<f32>,
) -> Value {
    let s = daylight.at(&lighting.phases, lighting.toning.as_ref(), hour);
    let color = |(c, m): (Vec3, f32)| {
        let srgb = super::display(c, 1.0);
        json!({"rgb": srgb, "multiplier": (m * 100.0).round() / 100.0})
    };
    let mut key = json!({
        "hour": (hour * 4.0).round() / 4.0,
        "sun": color(s.sun),
        "ambient": color(s.ambient),
        "sky": color(s.sky),
    });
    if let Some(m) = mood {
        key["mood"] = json!(m);
    }
    if let Some(u) = until {
        key["until"] = json!((u * 4.0).round() / 4.0);
    }
    key
}

/// The moods a shared profile becomes as the atmosphere's own: night and day held
/// between the phases, dawn and dusk at their middles.
fn own_from(daylight: &Daylight, lighting: &LightingConfig) -> Vec<Value> {
    if !daylight.keys.is_empty() {
        return serde_json::to_value(
            daylight
                .keys
                .iter()
                .map(|k| {
                    let mut v = json!({
                        "hour": k.hour,
                        "sun": {"rgb": k.sun.rgb, "multiplier": k.sun.multiplier},
                        "ambient": {"rgb": k.ambient.rgb, "multiplier": k.ambient.multiplier},
                        "sky": {"rgb": k.sky.rgb, "multiplier": k.sky.multiplier},
                    });
                    if let Some(m) = &k.mood {
                        v["mood"] = json!(m);
                    }
                    if let Some(u) = k.until {
                        v["until"] = json!(u);
                    }
                    v
                })
                .collect::<Vec<_>>(),
        )
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    }
    let p = lighting.phases;
    let mid = |a: f32, b: f32| (a + b) / 2.0;
    vec![
        key_at(
            daylight,
            lighting,
            mid(p.dawn_start, p.dawn_end),
            Some("dawn"),
            None,
        ),
        key_at(
            daylight,
            lighting,
            p.dawn_end + 0.5,
            Some("day"),
            Some(p.dusk_start - 0.5),
        ),
        key_at(
            daylight,
            lighting,
            mid(p.dusk_start, p.dusk_end),
            Some("dusk"),
            None,
        ),
        key_at(
            daylight,
            lighting,
            p.dusk_end + 0.5,
            Some("night"),
            Some(p.dawn_start - 0.5),
        ),
    ]
    .into_iter()
    .map(|mut k| {
        // Sorted by hour below.
        k["hour"] = json!(wrap_hour(k["hour"].as_f64().unwrap_or(0.0) as f32));
        k
    })
    .collect::<Vec<_>>()
    .into_iter()
    .fold(Vec::new(), |mut out: Vec<Value>, k| {
        out.push(k);
        out.sort_by(|a, b| {
            a["hour"]
                .as_f64()
                .unwrap_or(0.0)
                .total_cmp(&b["hour"].as_f64().unwrap_or(0.0))
        });
        out
    })
}

/// The hours of the four moods (their middles), or the quarters of the day.
fn mood_hours(keys: Option<&[Value]>) -> [(String, f32); 4] {
    let mut out = [
        ("Night".to_string(), 0.0),
        ("Dawn".to_string(), 6.5),
        ("Day".to_string(), 12.0),
        ("Dusk".to_string(), 18.5),
    ];
    if let Some(keys) = keys {
        for (i, name) in ["night", "dawn", "day", "dusk"].iter().enumerate() {
            if let Some(k) = keys
                .iter()
                .find(|k| k.get("mood").and_then(Value::as_str) == Some(name))
            {
                let h = k["hour"].as_f64().unwrap_or(0.0) as f32;
                let mid = k
                    .get("until")
                    .and_then(Value::as_f64)
                    .map_or(h, |u| wrap_hour(h + hours_between(h, u as f32) / 2.0));
                out[i].1 = mid;
            }
        }
    }
    out
}

fn format_hour(h: f32) -> String {
    let h = wrap_hour(h);
    format!(
        "{:02}:{:02}",
        h as u32,
        ((h.fract()) * 60.0).round() as u32 % 60
    )
}

/// The workbench. Returns its edits and what the stage should draw.
pub fn show(ui: &mut Ui, session: &mut Session, raw: &Value, view: View) -> Out {
    let mut out = Out {
        edits: Vec::new(),
        request: None,
        open: None,
    };
    let document = resolved(raw, view.content);
    let doc_path = session.document.clone();
    // The stage map: the one chosen, else the first.
    if session
        .stage
        .as_ref()
        .is_none_or(|s| !view.map_list.iter().any(|(r, _)| r == s))
    {
        session.stage = view.map_list.first().map(|(r, _)| r.clone());
    }
    if session.playing {
        let now = Instant::now();
        let dt = session
            .last_tick
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        session.hour = wrap_hour(session.hour + dt * 0.5);
        session.last_tick = Some(now);
        ui.ctx().request_repaint();
    } else {
        session.last_tick = None;
    }
    toolbar(ui, session, &view, &document, &mut out, raw);
    ui.add_space(4.0);
    let full = ui.available_rect_before_wrap();
    let side = 330.0f32.min(full.width() * 0.4);
    let left = Rect::from_min_max(full.min, pos2(full.right() - side - 8.0, full.bottom()));
    let right = Rect::from_min_max(pos2(full.right() - side, full.top()), full.max);
    let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left));
    let lighting_cfg = lighting(session, view.root).cloned();
    let daylight_now = daylight(&document, lighting_cfg.as_ref());
    // The stage, then the timeline and the key under it.
    let timeline_h = 96.0;
    let inspector_h = 150.0;
    let stage_rect = Rect::from_min_max(
        left.min,
        pos2(
            left.right(),
            (left.bottom() - timeline_h - inspector_h - 12.0).max(left.top() + 120.0),
        ),
    );
    let moved = stage(
        &mut left_ui,
        session,
        &view,
        &document,
        raw,
        stage_rect,
        &mut out,
    );
    if let Some(root) = session.stage.clone()
        && let Some(map) = view.maps.get_mut(&root)
    {
        // First seen here: the chosen view over the middle of the map; a view chosen
        // later keeps the place and the direction.
        if session.framed.as_deref() != Some(root.as_str())
            && let Some(size) = map.map.as_ref().map(|m| m.size)
        {
            map.camera = session
                .camera
                .camera([size as f32 / 2.0, size as f32 / 2.0], 0.0);
            session.framed = Some(root.clone());
            session.reframe = false;
        }
        if session.reframe {
            map.camera = session.camera.camera(map.camera.focus, map.camera.yaw);
            session.reframe = false;
        }
        move_camera(
            &mut map.camera,
            moved,
            session.camera == StageCamera::ThirdPerson,
        );
    }
    let timeline_rect = Rect::from_min_size(
        pos2(left.left(), stage_rect.bottom() + 6.0),
        vec2(left.width(), timeline_h),
    );
    timeline(
        &mut left_ui,
        session,
        &document,
        lighting_cfg.as_ref(),
        daylight_now.as_ref(),
        timeline_rect,
        &mut out,
    );
    let key_rect = Rect::from_min_max(pos2(left.left(), timeline_rect.bottom() + 6.0), left.max);
    let mut key_ui = left_ui.new_child(egui::UiBuilder::new().max_rect(key_rect));
    key_panel(&mut key_ui, session, &document, &mut out);
    let mut right_ui = ui.new_child(egui::UiBuilder::new().max_rect(right));
    egui::ScrollArea::vertical()
        .id_salt("atmosphere fields")
        .auto_shrink([false, false])
        .show(&mut right_ui, |ui| {
            scopes_panel(ui, session);
            ui.add_space(8.0);
            super::fields::sections(ui, session, raw, &document, &doc_path, &mut out.edits);
        });
    ui.allocate_rect(full, Sense::hover());
    // The fit steps once per picture read back.
    fit(session, raw, &document, &mut out);
    let _ = daylight_now;
    out
}

fn toolbar(
    ui: &mut Ui,
    session: &mut Session,
    view: &View,
    document: &Value,
    out: &mut Out,
    raw: &Value,
) {
    ui.horizontal_wrapped(|ui| {
        let name = document.get("name").and_then(Value::as_str).unwrap_or("Atmosphere");
        ui.label(RichText::new(name).size(15.0).color(TEXT));
        if let Some(base) = raw.get("base").and_then(Value::as_str) {
            ui.label(RichText::new(format!("over {base}")).color(FAINT).size(11.0));
        }
        ui.separator();
        ui.label(RichText::new("Seen on").color(SOFT).size(11.5));
        let shown = session
            .stage
            .as_ref()
            .and_then(|s| view.map_list.iter().find(|(r, _)| r == s))
            .map_or("No map", |(_, n)| n.as_str());
        egui::ComboBox::from_id_salt("atmosphere stage map")
            .selected_text(shown)
            .width(170.0)
            .show_ui(ui, |ui| {
                for (root, name) in view.map_list {
                    if ui
                        .selectable_label(session.stage.as_deref() == Some(root), name)
                        .clicked()
                    {
                        session.stage = Some(root.clone());
                    }
                }
            });
        ui.separator();
        for (layout, label, tip) in [
            (Layout::One, "One", "The atmosphere at the hour"),
            (Layout::Hours, "Four moods", "Night, dawn, day and dusk side by side"),
            (Layout::Compare, "A/B", "Against its saved self, another atmosphere or the reference"),
        ] {
            if ui
                .selectable_label(session.layout == layout, label)
                .on_hover_text(tip)
                .clicked()
            {
                session.layout = layout;
            }
        }
        if session.layout == Layout::Compare {
            let label = match &session.against {
                Against::Saved => "Saved".to_string(),
                Against::Reference => "Reference".to_string(),
                Against::Atmosphere(id) => view
                    .content
                    .and_then(|c| c.atmospheres.get(id))
                    .and_then(|d| d.get("name").and_then(Value::as_str))
                    .unwrap_or(id)
                    .to_string(),
            };
            egui::ComboBox::from_id_salt("atmosphere against")
                .selected_text(label)
                .width(150.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut session.against, Against::Saved, "Saved");
                    if session.reference.is_some() {
                        ui.selectable_value(&mut session.against, Against::Reference, "Reference");
                    }
                    if let Some(content) = view.content {
                        let mut list: Vec<(&String, &str)> = content
                            .atmospheres
                            .iter()
                            .map(|(id, d)| (id, d.get("name").and_then(Value::as_str).unwrap_or(id)))
                            .collect();
                        list.sort_by_key(|(_, n)| n.to_lowercase());
                        for (id, name) in list {
                            ui.selectable_value(
                                &mut session.against,
                                Against::Atmosphere(id.clone()),
                                name,
                            );
                        }
                    }
                });
        }
        ui.separator();
        for (camera, label, tip) in [
            (StageCamera::Rts, "RTS", "The game's camera from above"),
            (
                StageCamera::ThirdPerson,
                "Third person",
                "Behind a unit, towards the forest beyond the map",
            ),
        ] {
            if ui
                .selectable_label(session.camera == camera, label)
                .on_hover_text(tip)
                .clicked()
            {
                session.camera = camera;
                session.reframe = true;
            }
        }
        ui.separator();
        let play = if session.playing { "Pause" } else { "Play" };
        if ui.button(play).on_hover_text("Run the day: two hours a second").clicked() {
            session.playing = !session.playing;
        }
        let mut h = session.hour;
        if ui
            .add(
                egui::Slider::new(&mut h, 0.0..=23.99)
                    .step_by(0.25)
                    .custom_formatter(|v, _| format_hour(v as f32)),
            )
            .changed()
        {
            session.hour = h;
        }
        ui.separator();
        if ui
            .button("Reference…")
            .on_hover_text("A screenshot to compare with and match")
            .clicked()
            && let Some(file) = rfd::FileDialog::new()
                .add_filter("Pictures", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
        {
            match load_reference(&file) {
                Ok(r) => {
                    session.reference = Some(r);
                    session.layout = Layout::Compare;
                    session.against = Against::Reference;
                }
                Err(e) => session.error = Some(e),
            }
        }
        let can_fit = session.reference.is_some() && session.fit.is_none();
        if ui
            .add_enabled(can_fit, egui::Button::new("Match reference"))
            .on_hover_text("Moves the sun, the ambient and their tints towards the reference's shadows and highlights, and takes the fog's colour from its far ground")
            .clicked()
        {
            let knobs = Knobs {
                sun_strength: number(document, "/light/sunStrength").unwrap_or(1.0) as f32,
                ambient_strength: number(document, "/light/ambientStrength").unwrap_or(1.0) as f32,
                sun_tint: tint_of(document, "/light/sunTint"),
                ambient_tint: tint_of(document, "/light/ambientTint"),
            };
            session.fit = Some((6, knobs));
            session.read_key = None;
        }
        ui.separator();
        if ui.button("Clone").on_hover_text("A new atmosphere, a copy of this one").clicked() {
            out.edits.extend(new_from(view.content, &session.document, raw, document, false, &mut out.open));
        }
        if ui
            .button("Derive")
            .on_hover_text("A new atmosphere holding only its differences from this one")
            .clicked()
        {
            out.edits.extend(new_from(view.content, &session.document, raw, document, true, &mut out.open));
        }
        if ui.button("New").on_hover_text("A new atmosphere from neutral moods").clicked() {
            out.edits.extend(new_neutral(view.content, &mut out.open));
        }
    });
    if let Some(error) = &session.error {
        ui.colored_label(ERROR, error);
    }
}

fn tint_of(document: &Value, pointer: &str) -> Vec3 {
    document
        .pointer(pointer)
        .and_then(Value::as_str)
        .and_then(parse_hex)
        .map_or(Vec3::ONE, |c| {
            Vec3::new(f32::from(c[0]), f32::from(c[1]), f32::from(c[2])) / 255.0
        })
}

fn unique_id(content: Option<&canopy_content::Content>, wanted: &str) -> String {
    let taken = |id: &str| content.is_some_and(|c| c.atmospheres.contains_key(id));
    if !taken(wanted) {
        return wanted.into();
    }
    (2..)
        .map(|n| format!("{wanted}-{n}"))
        .find(|id| !taken(id))
        .unwrap_or_default()
}

fn create(id: &str, value: Value, label: &str) -> Edit {
    let name = id.trim_start_matches("atmosphere.");
    let document = format!("landscape/atmospheres/{name}.json");
    Edit {
        label: label.into(),
        context: Context {
            editor: Kind::Atmospheres,
            document: document.clone(),
            pointer: None,
        },
        commands: vec![Command::Create { document, value }],
        merge: None,
    }
}

fn new_from(
    content: Option<&canopy_content::Content>,
    _document: &str,
    raw: &Value,
    resolved: &Value,
    derive: bool,
    open: &mut Option<String>,
) -> Option<Edit> {
    let id = resolved.get("id").and_then(Value::as_str)?;
    let name = resolved.get("name").and_then(Value::as_str).unwrap_or(id);
    let new_id = unique_id(
        content,
        &format!("{id}-{}", if derive { "derived" } else { "copy" }),
    );
    let value = if derive {
        json!({"id": new_id, "name": format!("{name} variant"), "base": id})
    } else {
        let mut v = raw.clone();
        v["id"] = json!(new_id);
        v["name"] = json!(format!("{name} copy"));
        v
    };
    *open = Some(new_id.clone());
    Some(create(
        &new_id,
        value,
        if derive {
            "Derive atmosphere"
        } else {
            "Clone atmosphere"
        },
    ))
}

/// A neutral atmosphere: four moods of plain daylight, no fog.
fn new_neutral(
    content: Option<&canopy_content::Content>,
    open: &mut Option<String>,
) -> Option<Edit> {
    let id = unique_id(content, "atmosphere.new");
    let c = |rgb: [u8; 3], m: f64| json!({"rgb": rgb, "multiplier": m});
    let value = json!({
        "id": id,
        "name": "New atmosphere",
        "daylight": {"keys": [
            {"hour": 5.75, "mood": "dawn", "sun": c([255, 196, 150], 1.6), "ambient": c([214, 206, 220], 2.0), "sky": c([214, 206, 220], 1.0)},
            {"hour": 7.0, "until": 17.5, "mood": "day", "sun": c([255, 255, 255], 3.2), "ambient": c([245, 248, 245], 3.0), "sky": c([222, 233, 249], 1.5)},
            {"hour": 18.75, "mood": "dusk", "sun": c([255, 170, 120], 1.6), "ambient": c([200, 190, 214], 2.0), "sky": c([200, 190, 214], 1.0)},
            {"hour": 20.0, "until": 4.5, "mood": "night", "sun": c([160, 180, 230], 0.5), "ambient": c([150, 170, 220], 0.9), "sky": c([150, 170, 220], 0.45)}
        ]},
        "light": {
            "sunTint": "#ffffff", "sunStrength": 2.7, "sunDirection": 118, "sunHeight": 38,
            "ambientTint": "#ffffff", "ambientStrength": 0.55, "skyTint": "#ffffff",
            "fillStrength": 0.75, "shadowSoftness": 4.5
        },
        "canopy": {"height": 150, "scale": 100, "coverage": 0.45, "softness": 0.12, "strength": 0.0, "sway": 1.2, "speed": 0.3, "seed": 1},
        "grade": {"exposure": 1.15, "contrast": 1.0, "saturation": 1.0, "highlightShoulder": 0.5, "shadowTint": "#2e4a78", "highlightTint": "#fff0cc", "splitStrength": 0, "vignette": 0.3},
        "contact": {"strength": 0.85, "radius": 2.0, "bias": 0.06},
        "shafts": {"enabled": false, "color": "#8b9478", "density": 0.0004, "shaftDensity": 0.0012, "baseHeight": 0.5, "heightFalloff": 24, "sunStrength": 1.6, "noiseScale": 0.05, "noiseStrength": 0.8, "driftSpeed": 0.3},
        "haze": {"color": "#7e8870", "start": 150, "end": 850}
    });
    *open = Some(id.clone());
    Some(create(&id, value, "New atmosphere"))
}

fn load_reference(file: &Path) -> Result<Reference, String> {
    let image = image::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
    // Measured at most 1280 wide: plenty for the scopes.
    let image = if image.width() > 1280 {
        image.resize(
            1280,
            1280 * image.height() / image.width(),
            image::imageops::FilterType::Triangle,
        )
    } else {
        image
    };
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let pixels = rgba.into_raw();
    let stats = scopes::measure(width, height, &pixels);
    Ok(Reference {
        file: file.to_path_buf(),
        width,
        height,
        pixels,
        stats,
        texture: None,
    })
}

/// The panes the layout shows: (label, document to light, hour).
fn panes(session: &Session, view: &View, document: &Value) -> Vec<(String, Value, f32)> {
    match session.layout {
        Layout::One => vec![(format_hour(session.hour), document.clone(), session.hour)],
        Layout::Hours => mood_hours(own_keys(document).as_deref())
            .into_iter()
            .map(|(name, h)| (format!("{name} · {}", format_hour(h)), document.clone(), h))
            .collect(),
        Layout::Compare => {
            let other = match &session.against {
                Against::Saved => view.root.and_then(|root| {
                    let text = std::fs::read(root.join(&session.document)).ok()?;
                    let raw: Value = serde_json::from_slice(&text).ok()?;
                    Some(("Saved".to_string(), resolved(&raw, view.content)))
                }),
                Against::Atmosphere(id) => view.content.and_then(|c| {
                    let d = c.atmospheres.get(id)?;
                    let name = d
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string();
                    Some((name, d.clone()))
                }),
                Against::Reference => None,
            };
            let mut out = vec![("Now".to_string(), document.clone(), session.hour)];
            if let Some((name, d)) = other {
                out.push((name, d, session.hour));
            }
            out
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stage(
    ui: &mut Ui,
    session: &mut Session,
    view: &View,
    document: &Value,
    raw: &Value,
    rect: Rect,
    out: &mut Out,
) -> Moved {
    ui.painter()
        .rect_filled(rect, 6, Color32::from_rgb(0x18, 0x18, 0x1b));
    let Some(stage) = session.stage.clone() else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No map to see it on",
            FontId::proportional(13.0),
            FAINT,
        );
        return Moved::default();
    };
    let shown = panes(session, view, document);
    let reference = session.layout == Layout::Compare
        && session.against == Against::Reference
        && session.reference.is_some();
    let count = shown.len() + usize::from(reference);
    let (cols, rows) = match count {
        1 => (1, 1),
        2 => (2, 1),
        _ => (2, 2),
    };
    let gap = 4.0;
    let cell = vec2(
        (rect.width() - gap * (cols as f32 - 1.0)) / cols as f32,
        (rect.height() - gap * (rows as f32 - 1.0)) / rows as f32,
    );
    // Each pane 16:9 inside its cell.
    let aspect = 16.0 / 9.0;
    let pane_size = if cell.x / cell.y > aspect {
        vec2(cell.y * aspect, cell.y)
    } else {
        vec2(cell.x, cell.x / aspect)
    };
    let pane_rect = |i: usize| {
        let (c, r) = (i % cols, i / cols);
        let min = rect.min + vec2(c as f32 * (cell.x + gap), r as f32 * (cell.y + gap));
        Rect::from_center_size(min + cell / 2.0, pane_size)
    };
    let biome = view
        .maps
        .get(&stage)
        .and_then(|m| m.map.as_ref())
        .map(|m| m.biome().to_string());
    let mut pane_list = Vec::new();
    let mut read_key_value = 0u64;
    if let Some(biome) = &biome {
        for (_, doc, hour) in &shown {
            match scene_light(session, view, biome, doc) {
                Ok(light) => {
                    pane_list.push(Pane {
                        light,
                        hour: *hour,
                        weather: weather_of(doc),
                    });
                }
                Err(e) => {
                    session.error = Some(e);
                    break;
                }
            }
        }
        if pane_list.len() == shown.len() {
            session.error = None;
        }
        read_key_value = hash(&shown[0].1, &format!("{} {}", shown[0].2, stage));
    }
    // Draw the pictures of last frame.
    let textures: Vec<Option<egui::TextureId>> = std::iter::once(view.scene_texture)
        .chain(view.pane_textures.iter().copied().map(Some))
        .collect();
    let ppp = ui.ctx().pixels_per_point();
    let mut moved = Moved::default();
    for (i, (label, _, _)) in shown.iter().enumerate() {
        let r = pane_rect(i);
        match textures.get(i).copied().flatten() {
            Some(t) => {
                ui.painter().image(
                    t,
                    r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                ui.painter().rect_filled(r, 4, SELECTED);
            }
        }
        ui.painter().text(
            r.left_top() + vec2(8.0, 6.0),
            Align2::LEFT_TOP,
            label,
            FontId::proportional(12.0),
            Color32::from_white_alpha(220),
        );
        let response = ui.interact(
            r,
            ui.id().with(("atmosphere pane", i)),
            Sense::click_and_drag(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Other, true, format!("Stage {label}"))
        });
        camera_input(ui, &response, &mut moved);
        if i == 0
            && response.clicked()
            && session.picking.is_some()
            && let Some(read) = view.readback
            && let Some(pos) = response.interact_pointer_pos()
        {
            let u = ((pos.x - r.left()) / r.width() * read.width as f32) as usize;
            let v = ((pos.y - r.top()) / r.height() * read.height as f32) as usize;
            let at = (v.min(read.height as usize - 1) * read.width as usize
                + u.min(read.width as usize - 1))
                * 4;
            if let Some(p) = read.pixels.get(at..at + 3) {
                pick(session, raw, document, [p[0], p[1], p[2]], out);
            }
        }
    }
    if reference && let Some(rf) = session.reference.as_mut() {
        let r = pane_rect(shown.len());
        let texture = rf.texture.get_or_insert_with(|| {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [rf.width as usize, rf.height as usize],
                &rf.pixels,
            );
            ui.ctx()
                .load_texture("atmosphere reference", image, egui::TextureOptions::LINEAR)
        });
        // The reference keeps its own shape inside the pane.
        let ra = rf.width as f32 / rf.height.max(1) as f32;
        let fit = if r.width() / r.height() > ra {
            vec2(r.height() * ra, r.height())
        } else {
            vec2(r.width(), r.width() / ra)
        };
        let shown_rect = Rect::from_center_size(r.center(), fit);
        ui.painter().image(
            texture.id(),
            shown_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let name = rf
            .file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Reference");
        ui.painter().text(
            shown_rect.left_top() + vec2(8.0, 6.0),
            Align2::LEFT_TOP,
            name,
            FontId::proportional(12.0),
            Color32::from_white_alpha(220),
        );
        let response = ui.interact(
            shown_rect,
            ui.id().with("atmosphere reference"),
            Sense::click(),
        );
        if response.clicked()
            && session.picking.is_some()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let u = ((pos.x - shown_rect.left()) / shown_rect.width() * rf.width as f32) as usize;
            let v = ((pos.y - shown_rect.top()) / shown_rect.height() * rf.height as f32) as usize;
            let at = (v.min(rf.height as usize - 1) * rf.width as usize
                + u.min(rf.width as usize - 1))
                * 4;
            if let Some(p) = rf.pixels.get(at..at + 3) {
                let c = [p[0], p[1], p[2]];
                pick(session, raw, document, c, out);
            }
        }
    }
    if session.picking.is_some() {
        ui.painter().text(
            rect.center_bottom() - vec2(0.0, 10.0),
            Align2::CENTER_BOTTOM,
            "Click a picture to take its colour (Esc stops)",
            FontId::proportional(12.0),
            TEXT,
        );
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            session.picking = None;
        }
    }
    if pane_list.is_empty() {
        if biome.is_none() {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "Loading the map…",
                FontId::proportional(13.0),
                FAINT,
            );
        }
        // The map loads first: the shell prepares it when asked.
        out.request = Some(Request {
            stage,
            size: [16, 16],
            panes: Vec::new(),
            read: false,
            close: false,
        });
        return moved;
    }
    // Read back when what the first pane shows changed (scopes), at most every 300 ms,
    // and every frame while fitting.
    let changed = session.read_key != Some(read_key_value);
    let due = session
        .read_at
        .is_none_or(|t| t.elapsed() > Duration::from_millis(300));
    let read = (changed && due) || session.picking.is_some() && due || session.fit.is_some();
    if read {
        session.read_key = Some(read_key_value);
        session.read_at = Some(Instant::now());
    } else if changed {
        ui.ctx().request_repaint_after(Duration::from_millis(320));
    }
    if let Some(r) = view.readback {
        session.stats = Some(scopes::measure(r.width, r.height, &r.pixels));
    }
    let size = [
        (pane_size.x * ppp).round() as u32,
        (pane_size.y * ppp).round() as u32,
    ];
    out.request = Some(Request {
        stage,
        size,
        panes: pane_list,
        read,
        close: session.camera == StageCamera::ThirdPerson,
    });
    moved
}

/// How the panes moved the camera this frame: a pan and a turn in points, a zoom in
/// scroll points.
#[derive(Debug, Default, Clone, Copy)]
struct Moved {
    pan: egui::Vec2,
    turn: egui::Vec2,
    zoom: f32,
}

fn camera_input(ui: &Ui, response: &egui::Response, moved: &mut Moved) {
    if response.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.alt) {
        moved.pan += response.drag_delta();
    }
    if response.dragged_by(egui::PointerButton::Secondary)
        || response.dragged_by(egui::PointerButton::Middle)
        || (response.dragged_by(egui::PointerButton::Primary) && ui.input(|i| i.modifiers.alt))
    {
        moved.turn += response.drag_delta();
    }
    if response.hovered() {
        moved.zoom += ui.input(|i| i.smooth_scroll_delta.y);
    }
}

fn move_camera(camera: &mut crate::map::Camera, moved: Moved, close: bool) {
    camera.yaw -= moved.turn.x * 0.008;
    // The third-person view keeps the game's aim: turning looks round, zooming moves the
    // eye in and out.
    if close {
        camera.distance = (camera.distance * (-moved.zoom * 0.002).exp()).clamp(3.0, 40.0);
    } else {
        camera.pitch = (camera.pitch + moved.turn.y * 0.006).clamp(0.25, 1.5);
        camera.distance = (camera.distance * (-moved.zoom * 0.002).exp()).clamp(8.0, 2000.0);
    }
    let speed = if close { 0.1 } else { camera.distance * 0.0025 };
    let (s, c) = camera.yaw.sin_cos();
    // Dragging pulls the ground along.
    camera.focus[0] -= (c * moved.pan.x - s * moved.pan.y) * speed;
    camera.focus[1] -= (-s * moved.pan.x - c * moved.pan.y) * speed;
}

/// Puts a picked colour into the slot being filled.
fn pick(session: &mut Session, raw: &Value, document: &Value, color: [u8; 3], out: &mut Out) {
    let Some(slot) = session.picking.take() else {
        return;
    };
    let doc = session.document.clone();
    match slot {
        Slot::Field(pointer) => {
            out.edits.push(edit(
                &doc,
                "Pick colour",
                pointer,
                set_commands(&doc, raw, pointer, json!(hex(color))),
                false,
            ));
        }
        Slot::Key(index, part) => {
            if let Some(mut keys) = own_keys(document)
                && let Some(key) = keys.get_mut(index)
            {
                key[part]["rgb"] = json!(color);
                out.edits.push(daylight_edit(
                    &doc,
                    raw,
                    document,
                    keys,
                    "Pick colour",
                    false,
                ));
            }
        }
    }
}

/// The edit that replaces the atmosphere's own keys.
pub fn daylight_edit(
    doc: &str,
    raw: &Value,
    document: &Value,
    keys: Vec<Value>,
    label: &str,
    merge: bool,
) -> Edit {
    let _ = document;
    let commands = set_commands(doc, raw, "/daylight", json!({"keys": keys}));
    edit(doc, label, "/daylight", commands, merge)
}

/// The day as a bar: the light's colour over it, the moods as blocks held between their
/// hours, extra keys as marks, and the hour shown.
#[allow(clippy::too_many_arguments)]
fn timeline(
    ui: &mut Ui,
    session: &mut Session,
    document: &Value,
    lighting: Option<&LightingConfig>,
    daylight: Option<&Daylight>,
    rect: Rect,
    out: &mut Out,
) {
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 6, RAISED);
    let bar = Rect::from_min_max(rect.min + vec2(10.0, 22.0), rect.max - vec2(10.0, 22.0));
    let x_of = |h: f32| bar.left() + wrap_hour(h) / 24.0 * bar.width();
    let h_of = |x: f32| ((x - bar.left()) / bar.width() * 24.0).clamp(0.0, 23.999);
    // The light over the day.
    if let (Some(d), Some(l)) = (daylight, lighting) {
        let strip = super::strip(document, l);
        let _ = d;
        super::super::world::settings::paint_strip(
            ui,
            Rect::from_min_max(pos2(bar.left(), bar.bottom() - 10.0), bar.right_bottom()),
            &strip,
        );
    }
    for h in (0..=24).step_by(3) {
        let x = bar.left() + h as f32 / 24.0 * bar.width();
        painter.line_segment(
            [pos2(x, bar.bottom() + 1.0), pos2(x, bar.bottom() + 5.0)],
            Stroke::new(1.0, FAINT),
        );
        painter.text(
            pos2(x, bar.bottom() + 6.0),
            Align2::CENTER_TOP,
            format!("{h:02}"),
            FontId::proportional(10.0),
            FAINT,
        );
    }
    let doc = session.document.clone();
    let raw_keys = own_keys(document);
    let Some(keys) = raw_keys else {
        // A shared profile: its own keys start from it.
        let name = document
            .pointer("/daylight")
            .and_then(Value::as_str)
            .unwrap_or("?");
        painter.text(
            bar.left_top() + vec2(0.0, -16.0),
            Align2::LEFT_TOP,
            format!("Uses the shared daylight \u{201c}{name}\u{201d}"),
            FontId::proportional(12.0),
            SOFT,
        );
        let button = Rect::from_min_size(
            pos2(bar.right() - 150.0, bar.top() - 18.0),
            vec2(150.0, 22.0),
        );
        let r = ui.put(button, egui::Button::new("Make its own moods"));
        if r.clicked()
            && let (Some(d), Some(l)) = (daylight, lighting)
        {
            let keys = own_from(d, l);
            out.edits.push(daylight_edit(
                &doc,
                document,
                document,
                keys,
                "Own moods",
                false,
            ));
        }
        playhead(ui, session, bar, x_of(session.hour), h_of);
        return;
    };
    let block_y = Rect::from_min_max(bar.left_top(), pos2(bar.right(), bar.bottom() - 13.0));
    let mut hits: Vec<(usize, Part, Rect)> = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        let hour = key["hour"].as_f64().unwrap_or(0.0) as f32;
        let mood = key.get("mood").and_then(Value::as_str);
        let selected = session.key == Some(i);
        let fill = {
            let c = rgb_of(&key["sun"]["rgb"]);
            Color32::from_rgb(c[0], c[1], c[2])
        };
        let stroke = Stroke::new(
            if selected { 2.0 } else { 1.0 },
            if selected { TEXT } else { BORDER },
        );
        if let Some(until) = key.get("until").and_then(Value::as_f64).map(|u| u as f32) {
            let span = hours_between(hour, until);
            // Held: one block, two where it wraps past midnight.
            let segments = if hour + span <= 24.0 {
                vec![(hour, hour + span)]
            } else {
                vec![(hour, 24.0), (0.0, hour + span - 24.0)]
            };
            for (a, b) in &segments {
                let r = Rect::from_min_max(
                    pos2(bar.left() + a / 24.0 * bar.width(), block_y.top()),
                    pos2(bar.left() + b / 24.0 * bar.width(), block_y.bottom()),
                );
                painter.rect(
                    r,
                    4,
                    fill.gamma_multiply(0.85),
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            let (start, end) = (x_of(hour), x_of(until));
            let name = mood.unwrap_or("hold");
            let first = segments[0];
            let label_rect = Rect::from_min_max(
                pos2(bar.left() + first.0 / 24.0 * bar.width(), block_y.top()),
                pos2(bar.left() + first.1 / 24.0 * bar.width(), block_y.bottom()),
            );
            painter.text(
                label_rect.left_center() + vec2(6.0, 0.0),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(11.0),
                contrast(fill),
            );
            hits.push((
                i,
                Part::Start,
                Rect::from_center_size(
                    pos2(start, block_y.center().y),
                    vec2(8.0, block_y.height()),
                ),
            ));
            hits.push((
                i,
                Part::End,
                Rect::from_center_size(pos2(end, block_y.center().y), vec2(8.0, block_y.height())),
            ));
            for (a, b) in segments {
                hits.push((
                    i,
                    Part::Body,
                    Rect::from_min_max(
                        pos2(bar.left() + a / 24.0 * bar.width() + 4.0, block_y.top()),
                        pos2(bar.left() + b / 24.0 * bar.width() - 4.0, block_y.bottom()),
                    ),
                ));
            }
        } else {
            let x = x_of(hour);
            let c = pos2(x, block_y.center().y);
            let d = 7.0;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(0.0, -d),
                    c + vec2(d, 0.0),
                    c + vec2(0.0, d),
                    c + vec2(-d, 0.0),
                ],
                fill,
                stroke,
            ));
            if let Some(m) = mood {
                painter.text(
                    c + vec2(0.0, -d - 2.0),
                    Align2::CENTER_BOTTOM,
                    m,
                    FontId::proportional(10.0),
                    SOFT,
                );
            }
            hits.push((i, Part::Body, Rect::from_center_size(c, vec2(16.0, 18.0))));
        }
    }
    painter.text(
        bar.left_top() + vec2(0.0, -16.0),
        Align2::LEFT_TOP,
        "Moods and keys · drag edges to move transitions",
        FontId::proportional(11.0),
        FAINT,
    );
    // Buttons: add a mood or a key at the hour, remove the selected.
    let buttons = Rect::from_min_size(
        pos2(bar.right() - 250.0, rect.top() + 2.0),
        vec2(250.0, 18.0),
    );
    let mut buttons_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(buttons)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    let missing: Vec<&str> = MOODS
        .iter()
        .copied()
        .filter(|m| {
            !keys
                .iter()
                .any(|k| k.get("mood").and_then(Value::as_str) == Some(m))
        })
        .collect();
    let mut changed: Option<(Vec<Value>, &str)> = None;
    if session.key.is_some()
        && buttons_ui.small_button("Remove").clicked()
        && let Some(i) = session.key
    {
        let mut next = keys.clone();
        if next.len() > 1 && i < next.len() {
            next.remove(i);
            session.key = None;
            changed = Some((next, "Remove key"));
        }
    }
    if buttons_ui
        .small_button("Add key")
        .on_hover_text("A key at the hour shown, as the light is there")
        .clicked()
        && let (Some(d), Some(l)) = (daylight, lighting)
    {
        changed = insert_key(&keys, key_at(d, l, session.hour, None, None)).map(|k| (k, "Add key"));
    }
    buttons_ui.menu_button("Add mood", |ui| {
        for m in &missing {
            if ui.button(*m).clicked()
                && let (Some(d), Some(l)) = (daylight, lighting)
            {
                let until = (*m != "dawn" && *m != "dusk").then(|| wrap_hour(session.hour + 2.0));
                changed = insert_key(&keys, key_at(d, l, session.hour, Some(m), until))
                    .map(|k| (k, "Add mood"));
                ui.close();
            }
        }
        if missing.is_empty() {
            ui.label("Every mood is there");
        }
    });
    drop(buttons_ui);
    // Dragging and selecting.
    let response = ui.interact(
        rect,
        ui.id().with("atmosphere timeline"),
        Sense::click_and_drag(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, "Timeline"));
    let pointer = response.interact_pointer_pos();
    if response.drag_started()
        && let Some(p) = pointer
    {
        let hit = hits
            .iter()
            .find(|(_, part, r)| *part != Part::Body && r.contains(p))
            .or_else(|| hits.iter().find(|(_, _, r)| r.contains(p)));
        session.drag = Some(match hit {
            Some((i, part, _)) => {
                session.key = Some(*i);
                Drag {
                    key: *i,
                    part: *part,
                    grab: h_of(p.x),
                    keys: keys.clone(),
                }
            }
            None => Drag {
                key: 0,
                part: Part::Playhead,
                grab: 0.0,
                keys: Vec::new(),
            },
        });
    }
    if response.clicked()
        && let Some(p) = pointer
    {
        match hits.iter().find(|(_, _, r)| r.contains(p)) {
            Some((i, _, _)) => session.key = Some(*i),
            None => {
                session.hour = (h_of(p.x) * 4.0).round() / 4.0;
            }
        }
    }
    if let (Some(drag), Some(p)) = (session.drag.clone(), pointer)
        && response.dragged()
    {
        let h = (h_of(p.x) * 4.0).round() / 4.0;
        if drag.part == Part::Playhead {
            session.hour = h;
        } else if let Some(next) = drag_keys(&drag, h) {
            changed = Some((next, "Move mood"));
        }
    }
    if response.drag_stopped() {
        session.drag = None;
    }
    // Each mood and key named for screen readers and the editor's tests (hover only: the
    // timeline takes the clicks).
    for (i, part, r) in &hits {
        if *part != Part::Body {
            continue;
        }
        let key = &keys[*i];
        let name = match key.get("mood").and_then(Value::as_str) {
            Some(m) => format!("Mood {m}"),
            None => format!(
                "Key {}",
                format_hour(key["hour"].as_f64().unwrap_or(0.0) as f32)
            ),
        };
        ui.interact(
            *r,
            ui.id().with(("atmosphere key", *i, r.min.x as i32)),
            Sense::hover(),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, &name));
    }
    playhead(ui, session, bar, x_of(session.hour), h_of);
    if let Some((next, label)) = changed {
        let dragging = session.drag.is_some();
        out.edits.push(daylight_edit(
            &doc, document, document, next, label, dragging,
        ));
    }
}

fn playhead(ui: &Ui, session: &Session, bar: Rect, x: f32, _h_of: impl Fn(f32) -> f32) {
    let painter = ui.painter();
    painter.line_segment(
        [pos2(x, bar.top() - 4.0), pos2(x, bar.bottom())],
        Stroke::new(2.0, DIRTY),
    );
    painter.text(
        pos2(x + 4.0, bar.top() - 4.0),
        Align2::LEFT_BOTTOM,
        format_hour(session.hour),
        FontId::proportional(10.0),
        DIRTY,
    );
}

fn contrast(c: Color32) -> Color32 {
    let l = 0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b());
    if l > 140.0 {
        Color32::from_rgb(24, 24, 27)
    } else {
        Color32::WHITE
    }
}

/// `keys` with `key` in its place by hour; none where a key already stands.
fn insert_key(keys: &[Value], key: Value) -> Option<Vec<Value>> {
    let h = key["hour"].as_f64()?;
    if keys
        .iter()
        .any(|k| (k["hour"].as_f64().unwrap_or(-1.0) - h).abs() < 0.01)
    {
        return None;
    }
    let mut next = keys.to_vec();
    let at = next
        .iter()
        .position(|k| k["hour"].as_f64().unwrap_or(0.0) > h)
        .unwrap_or(next.len());
    next.insert(at, key);
    Some(next)
}

/// The keys with the dragged part at hour `h`, kept clear of their neighbours; none when
/// nothing moves.
fn drag_keys(drag: &Drag, h: f32) -> Option<Vec<Value>> {
    let mut keys = drag.keys.clone();
    let n = keys.len();
    let key = keys.get(drag.key)?.clone();
    let hour = key["hour"].as_f64()? as f32;
    let until = key.get("until").and_then(Value::as_f64).map(|u| u as f32);
    // Room: from the previous key's end to the next key's start (wrapping).
    let prev = &drag.keys[(drag.key + n - 1) % n];
    let next = &drag.keys[(drag.key + 1) % n];
    let prev_end = prev
        .get("until")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| prev["hour"].as_f64().unwrap_or(0.0)) as f32;
    let next_start = next["hour"].as_f64().unwrap_or(0.0) as f32;
    let span = until.map_or(0.0, |u| hours_between(hour, u));
    let clear = |from: f32, to: f32| {
        n == 1
            || (hours_between(prev_end, from) > 0.2
                && hours_between(to, next_start) > 0.2
                && hours_between(prev_end, from)
                    + hours_between(from, to)
                    + hours_between(to, next_start)
                    <= 24.01)
    };
    let (new_hour, new_until) = match drag.part {
        Part::Start => (h, until),
        Part::End => (hour, Some(h)),
        Part::Body => {
            let moved = wrap_hour(hour + (h - drag.grab));
            (moved, until.map(|_| wrap_hour(moved + span)))
        }
        Part::Playhead => return None,
    };
    let to = new_until.unwrap_or(new_hour);
    if new_until.is_some_and(|u| hours_between(new_hour, u) < 0.25) || !clear(new_hour, to) {
        return None;
    }
    let k = &mut keys[drag.key];
    k["hour"] = json!(new_hour);
    if let Some(u) = new_until {
        k["until"] = json!(u);
    }
    // Kept by ascending hour: a key moved past midnight moves in the list.
    keys.sort_by(|a, b| {
        a["hour"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&b["hour"].as_f64().unwrap_or(0.0))
    });
    (keys != drag.keys).then_some(keys)
}

/// The selected key: its mood, hours and three colours.
fn key_panel(ui: &mut Ui, session: &mut Session, document: &Value, out: &mut Out) {
    let doc = session.document.clone();
    let Some(keys) = own_keys(document) else {
        ui.label(RichText::new("Give it its own moods to edit them here.").color(FAINT));
        return;
    };
    let Some(i) = session.key.filter(|i| *i < keys.len()) else {
        ui.label(RichText::new("Select a mood or a key on the timeline.").color(FAINT));
        return;
    };
    let mut key = keys[i].clone();
    let before = key.clone();
    let mut label = "Edit key";
    ui.horizontal(|ui| {
        let mood = key
            .get("mood")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        ui.label(RichText::new("Mood").color(SOFT));
        egui::ComboBox::from_id_salt("atmosphere key mood")
            .selected_text(if mood.is_empty() { "Extra key" } else { &mood })
            .show_ui(ui, |ui| {
                if ui.selectable_label(mood.is_empty(), "Extra key").clicked() {
                    key.as_object_mut().map(|o| o.remove("mood"));
                    label = "Mood";
                }
                for m in MOODS {
                    if ui.selectable_label(mood == m, m).clicked() {
                        key["mood"] = json!(m);
                        label = "Mood";
                    }
                }
            });
        ui.label(RichText::new("From").color(SOFT));
        let mut h = key["hour"].as_f64().unwrap_or(0.0);
        if ui
            .add(
                egui::DragValue::new(&mut h)
                    .range(0.0..=23.75)
                    .speed(0.05)
                    .custom_formatter(|v, _| format_hour(v as f32)),
            )
            .changed()
        {
            key["hour"] = json!((h * 4.0).round() / 4.0);
            label = "Key hour";
        }
        let mut held = key.get("until").is_some();
        if ui.checkbox(&mut held, "Holds until").changed() {
            if held {
                key["until"] = json!(wrap_hour(h as f32 + 2.0));
            } else {
                key.as_object_mut().map(|o| o.remove("until"));
            }
            label = "Hold";
        }
        if let Some(mut u) = key.get("until").and_then(Value::as_f64)
            && ui
                .add(
                    egui::DragValue::new(&mut u)
                        .range(0.0..=24.0)
                        .speed(0.05)
                        .custom_formatter(|v, _| format_hour(v as f32)),
                )
                .changed()
        {
            key["until"] = json!((u * 4.0).round() / 4.0);
            label = "Hold";
        }
    });
    ui.add_space(4.0);
    for (part, name) in [("sun", "Sun"), ("ambient", "Ambient"), ("sky", "Sky")] {
        ui.horizontal(|ui| {
            ui.add_sized(
                [60.0, 18.0],
                egui::Label::new(RichText::new(name).color(SOFT)),
            );
            let mut rgb = rgb_of(&key[part]["rgb"]);
            if egui::widgets::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                key[part]["rgb"] = json!(rgb);
                label = "Key colour";
            }
            let mut m = key[part]["multiplier"].as_f64().unwrap_or(0.0);
            if ui
                .add(
                    egui::Slider::new(&mut m, 0.0..=10.0)
                        .step_by(0.01)
                        .text("×"),
                )
                .changed()
            {
                key[part]["multiplier"] = json!((m * 100.0).round() / 100.0);
                label = "Key strength";
            }
            let picking = session.picking == Some(Slot::Key(i, part));
            if ui
                .selectable_label(picking, "Pick")
                .on_hover_text("Take the colour from a picture")
                .clicked()
            {
                session.picking = if picking {
                    None
                } else {
                    Some(Slot::Key(i, part))
                };
            }
        });
    }
    if key != before {
        let mut next = keys.clone();
        next[i] = key;
        next.sort_by(|a, b| {
            a["hour"]
                .as_f64()
                .unwrap_or(0.0)
                .total_cmp(&b["hour"].as_f64().unwrap_or(0.0))
        });
        out.edits
            .push(daylight_edit(&doc, document, document, next, label, true));
    }
}

/// The scopes: the stage's numbers and histogram, the reference's beside them.
fn scopes_panel(ui: &mut Ui, session: &Session) {
    ui.label(crate::widgets::eyebrow("Scopes"));
    let Some(stats) = &session.stats else {
        ui.label(RichText::new("Measuring the stage…").color(FAINT));
        return;
    };
    let reference = session.reference.as_ref().map(|r| &r.stats);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
    ui.painter().rect_filled(rect, 4, RAISED);
    let bins = stats.histogram.len().max(1);
    let w = rect.width() / bins as f32;
    for (i, v) in stats.histogram.iter().enumerate() {
        let h = v * (rect.height() - 4.0);
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(rect.left() + i as f32 * w, rect.bottom() - h),
                pos2(rect.left() + (i + 1) as f32 * w - 0.5, rect.bottom()),
            ),
            0,
            SOFT,
        );
    }
    if let Some(r) = reference {
        let points: Vec<egui::Pos2> = r
            .histogram
            .iter()
            .enumerate()
            .map(|(i, v)| {
                pos2(
                    rect.left() + (i as f32 + 0.5) * w,
                    rect.bottom() - v * (rect.height() - 4.0),
                )
            })
            .collect();
        ui.painter()
            .add(egui::Shape::line(points, Stroke::new(1.5, DIRTY)));
    }
    let row = |ui: &mut Ui, name: &str, a: String, b: Option<String>| {
        ui.horizontal(|ui| {
            ui.add_sized(
                [110.0, 16.0],
                egui::Label::new(RichText::new(name).color(SOFT).size(11.5)),
            );
            ui.add_sized(
                [60.0, 16.0],
                egui::Label::new(RichText::new(a).color(TEXT).size(11.5).monospace()),
            );
            if let Some(b) = b {
                ui.label(RichText::new(b).color(DIRTY).size(11.5).monospace());
            }
        });
    };
    let f = |v: f32| format!("{v:.0}");
    row(ui, "Black level", f(stats.p1), reference.map(|r| f(r.p1)));
    row(
        ui,
        "Median",
        f(stats.median),
        reference.map(|r| f(r.median)),
    );
    row(ui, "White", f(stats.p99), reference.map(|r| f(r.p99)));
    row(
        ui,
        "Bright saturation",
        format!("{:.2}", stats.saturation),
        reference.map(|r| format!("{:.2}", r.saturation)),
    );
    row(
        ui,
        "Light pools",
        stats.pools.to_string(),
        reference.map(|r| r.pools.to_string()),
    );
    if reference.is_some() {
        ui.label(
            RichText::new("Grey: the stage · orange: the reference")
                .color(FAINT)
                .size(10.5),
        );
    }
}

/// One step of the fit per picture read back; the last one is an undo step of its own.
fn fit(session: &mut Session, raw: &Value, document: &Value, out: &mut Out) {
    let (Some((left, knobs)), Some(stats), Some(reference)) = (
        session.fit,
        session.stats.clone(),
        session.reference.as_ref(),
    ) else {
        return;
    };
    if session.read_key.is_none() {
        // Waiting for the first picture.
        return;
    }
    let next = scopes::fit_step(knobs, &stats, &reference.stats);
    let doc = session.document.clone();
    let tint = |v: Vec3| hex([v.x, v.y, v.z].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8));
    let round = |v: f32| (f64::from(v) * 1000.0).round() / 1000.0;
    let mut commands = Vec::new();
    let mut working = raw.clone();
    for (pointer, value) in [
        ("/light/sunStrength", json!(round(next.sun_strength))),
        (
            "/light/ambientStrength",
            json!(round(next.ambient_strength)),
        ),
        ("/light/sunTint", json!(tint(next.sun_tint))),
        ("/light/ambientTint", json!(tint(next.ambient_tint))),
    ] {
        let c = set_commands(&doc, &working, pointer, value.clone());
        // Keep the working copy in step so later fields find their objects.
        set_in(&mut working, pointer, value);
        commands.extend(c);
    }
    if left == 1 && document.pointer("/fog/distance/color").is_some() {
        let far = reference.stats.far;
        let c = super::display(far, 1.0);
        commands.extend(set_commands(
            &doc,
            &working,
            "/fog/distance/color",
            json!(hex(c)),
        ));
    }
    out.edits
        .push(edit(&doc, "Match reference", "/light", commands, true));
    session.fit = (left > 1).then_some((left - 1, next));
    session.read_key = None;
}

fn set_in(v: &mut Value, pointer: &str, value: Value) {
    let mut at = v;
    let parts: Vec<&str> = pointer.trim_start_matches('/').split('/').collect();
    for (i, p) in parts.iter().enumerate() {
        if i + 1 == parts.len() {
            at[*p] = value;
            return;
        }
        if at.get(*p).is_none() {
            at[*p] = json!({});
        }
        at = &mut at[*p];
    }
}
