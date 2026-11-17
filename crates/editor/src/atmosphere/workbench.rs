//! The atmosphere workbench (M7, D124, D182): an atmosphere seen on any map, alone or
//! against another (its saved self, another atmosphere, a reference picture); its fields
//! by section; scopes and an eyedropper that takes a colour from a picture.

use super::scopes::{self, Stats};
use crate::document::{Command, Context};
use crate::library::Kind;
use crate::stage::{Pane, Readback, SceneLight};
use crate::tabs::Edit;
use crate::theme::*;
use canopy_render::environment::{Weather, srgb_to_linear};
use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How the stage shows the atmosphere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// One picture.
    #[default]
    One,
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

/// A picture to compare with.
pub struct Reference {
    pub file: PathBuf,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub stats: Stats,
    texture: Option<egui::TextureHandle>,
}

/// One open atmosphere's workbench.
pub struct Session {
    pub document: String,
    /// The map it is seen on (a map package's folder).
    pub stage: Option<String>,
    pub layout: Layout,
    pub against: Against,
    pub reference: Option<Reference>,
    /// The colour field the eyedropper fills, by pointer.
    pub picking: Option<&'static str>,
    pub stats: Option<Stats>,
    /// The look of each document shown, by what decides it.
    lights: Vec<(u64, Arc<SceneLight>)>,
    sources: Option<(usize, canopy_render::look::Sources)>,
    /// What was last read back, so the scopes follow changes.
    read_key: Option<u64>,
    read_at: Option<Instant>,
    pub error: Option<String>,
    /// Sections shown open.
    pub(super) open: Vec<&'static str>,
    /// The map the camera was last framed on.
    framed: Option<String>,
}

impl Session {
    pub fn new(document: &str) -> Self {
        Self {
            document: document.to_string(),
            stage: None,
            layout: Layout::One,
            against: Against::Saved,
            reference: None,
            picking: None,
            stats: None,
            lights: Vec::new(),
            sources: None,
            read_key: None,
            read_at: None,
            error: None,
            open: vec!["Sun", "Sky", "Camera"],
            framed: None,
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

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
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
    let biome =
        canopy_render::look::load(sources, biome, Some(SHOWN), None).map_err(|e| e.message)?;
    let light = Arc::new(SceneLight { biome });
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
    toolbar(ui, session, &view, &document, &mut out, raw);
    ui.add_space(4.0);
    let full = ui.available_rect_before_wrap();
    let side = 360.0f32.min(full.width() * 0.42);
    let left = Rect::from_min_max(full.min, pos2(full.right() - side - 8.0, full.bottom()));
    let right = Rect::from_min_max(pos2(full.right() - side, full.top()), full.max);
    let mut left_ui = ui.new_child(egui::UiBuilder::new().max_rect(left));
    let moved = stage(&mut left_ui, session, &view, &document, raw, left, &mut out);
    if let Some(root) = session.stage.clone()
        && let Some(map) = view.maps.get_mut(&root)
    {
        // First seen here: framed at game zoom over the middle of the map.
        if session.framed.as_deref() != Some(root.as_str())
            && let Some(size) = map.map.as_ref().map(|m| m.size)
        {
            map.camera = crate::map::Camera {
                focus: [size as f32 / 2.0, size as f32 / 2.0],
                distance: 70.0,
                yaw: 0.0,
                pitch: 0.95,
                lens: None,
            };
            session.framed = Some(root.clone());
        }
        move_camera(&mut map.camera, moved);
    }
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
        let name = document
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Atmosphere");
        ui.label(RichText::new(name).size(15.0).color(TEXT));
        if let Some(base) = raw.get("base").and_then(Value::as_str) {
            ui.label(
                RichText::new(format!("over {base}"))
                    .color(FAINT)
                    .size(11.0),
            );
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
            (Layout::One, "One", "The atmosphere alone"),
            (
                Layout::Compare,
                "A/B",
                "Against its saved self, another atmosphere or the reference",
            ),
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
                            .map(|(id, d)| {
                                (id, d.get("name").and_then(Value::as_str).unwrap_or(id))
                            })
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
        if ui
            .button("Reference…")
            .on_hover_text("A screenshot to compare with and pick colours from")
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
        ui.separator();
        if ui
            .button("Clone")
            .on_hover_text("A new atmosphere, a copy of this one")
            .clicked()
        {
            out.edits
                .extend(new_from(view.content, raw, document, false, &mut out.open));
        }
        if ui
            .button("Derive")
            .on_hover_text("A new atmosphere holding only its differences from this one")
            .clicked()
        {
            out.edits
                .extend(new_from(view.content, raw, document, true, &mut out.open));
        }
        if ui
            .button("New")
            .on_hover_text("A new atmosphere in plain daylight")
            .clicked()
        {
            out.edits.extend(new_plain(view.content, &mut out.open));
        }
    });
    if let Some(error) = &session.error {
        ui.colored_label(ERROR, error);
    }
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

/// A copy of the atmosphere, or (`derive`) one holding only `base` and its differences
/// (none yet).
fn new_from(
    content: Option<&canopy_content::Content>,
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

/// A plain atmosphere: a white sun from the south-east, a blue sky, no fog; the rest at
/// the renderer's defaults.
fn new_plain(content: Option<&canopy_content::Content>, open: &mut Option<String>) -> Option<Edit> {
    let id = unique_id(content, "atmosphere.new");
    let value = json!({
        "id": id,
        "name": "New atmosphere",
        "light": {
            "sunDirection": super::sun_vector(135.0, 45.0),
            "sunColor": [1.0, 0.96, 0.9],
            "sunIntensity": 10.0,
            "skyColor": [0.35, 0.45, 0.65],
            "skyIntensity": 1.0,
            "lowerColor": [0.22, 0.19, 0.15],
            "exposure": 1.0
        }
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

/// The panes the layout shows: (label, document to light).
fn panes(session: &Session, view: &View, document: &Value) -> Vec<(String, Value)> {
    let now = ("Now".to_string(), document.clone());
    match session.layout {
        Layout::One => vec![now],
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
            let mut out = vec![now];
            out.extend(other);
            out
        }
    }
}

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
    let cols = count.min(2);
    let gap = 4.0;
    let cell = vec2(
        (rect.width() - gap * (cols as f32 - 1.0)) / cols as f32,
        rect.height(),
    );
    // Each pane 16:9 inside its cell.
    let aspect = 16.0 / 9.0;
    let pane_size = if cell.x / cell.y > aspect {
        vec2(cell.y * aspect, cell.y)
    } else {
        vec2(cell.x, cell.x / aspect)
    };
    let pane_rect = |i: usize| {
        let min = rect.min + vec2(i as f32 * (cell.x + gap), 0.0);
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
        for (_, doc) in &shown {
            match scene_light(session, view, biome, doc) {
                Ok(light) => {
                    pane_list.push(Pane {
                        light,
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
        read_key_value = hash(&shown[0].1, &stage);
    }
    // Draw the pictures of last frame.
    let textures: Vec<Option<egui::TextureId>> = std::iter::once(view.scene_texture)
        .chain(view.pane_textures.iter().copied().map(Some))
        .collect();
    let ppp = ui.ctx().pixels_per_point();
    let mut moved = Moved::default();
    for (i, (label, _)) in shown.iter().enumerate() {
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
        if session.layout == Layout::Compare {
            ui.painter().text(
                r.left_top() + vec2(8.0, 6.0),
                Align2::LEFT_TOP,
                label,
                FontId::proportional(12.0),
                Color32::from_white_alpha(220),
            );
        }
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
                pick(session, raw, [p[0], p[1], p[2]], out);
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
                pick(session, raw, c, out);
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
        });
        return moved;
    }
    // Read back when what the first pane shows changed (scopes), at most every 300 ms.
    let changed = session.read_key != Some(read_key_value);
    let due = session
        .read_at
        .is_none_or(|t| t.elapsed() > Duration::from_millis(300));
    let read = (changed || session.picking.is_some()) && due;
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

fn move_camera(camera: &mut crate::map::Camera, moved: Moved) {
    camera.yaw -= moved.turn.x * 0.008;
    camera.pitch = (camera.pitch + moved.turn.y * 0.006).clamp(0.25, 1.5);
    camera.distance = (camera.distance * (-moved.zoom * 0.002).exp()).clamp(8.0, 2000.0);
    let speed = camera.distance * 0.0025;
    let (s, c) = camera.yaw.sin_cos();
    // Dragging pulls the ground along.
    camera.focus[0] -= (c * moved.pan.x - s * moved.pan.y) * speed;
    camera.focus[1] -= (-s * moved.pan.x - c * moved.pan.y) * speed;
}

/// Puts a picked colour (display sRGB) into the field being filled: as linear light in a
/// linear colour field, as `#rrggbb` in a fog's.
fn pick(session: &mut Session, raw: &Value, color: [u8; 3], out: &mut Out) {
    let Some(pointer) = session.picking.take() else {
        return;
    };
    let doc = session.document.clone();
    let value = if super::fields::is_linear(pointer) {
        let round = |v: f32| (f64::from(v) * 1e4).round() / 1e4;
        json!(color.map(|c| round(srgb_to_linear(f32::from(c) / 255.0))))
    } else {
        json!(hex(color))
    };
    out.edits.push(Edit {
        label: "Pick colour".into(),
        context: Context {
            editor: Kind::Atmospheres,
            document: doc.clone(),
            pointer: Some(pointer.into()),
        },
        commands: set_commands(&doc, raw, pointer, value),
        merge: None,
    });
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
