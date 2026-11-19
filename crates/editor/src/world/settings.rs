//! The map editor's one panel, on the right (D142): what the toolbar's category holds.
//! Select: what is selected, with its turn, drops, wares and fields. Terrain, Ground,
//! Foliage and Doodads: the chosen tool's settings (`strip.rs`), the lights' (`lights.rs`).
//! Map: the map's own settings (its name, description and picture, its size, its biome,
//! weather, time of day, atmosphere and water, a mission's players and tech, symmetry, its
//! script). Debug: the views and overlays for checking it.

use super::{Picked, catalog, palette::Palette};
use crate::document::{Command, Sample};
use crate::map::Session;
use crate::map::view::{Docs, step};
use crate::tabs::Edit;
use crate::theme::*;
use crate::widgets::eyebrow;
use canopy_content::map::blocks::{Block, BlockKind, Blocks};
use canopy_content::map::{DAY_MINUTES, MAP_HALO, MAX_DAY_MINUTES, WeatherKind};
use egui::{Color32, RichText, Sense, Ui, vec2};
use serde_json::{Value, json};
use std::path::Path;

/// Cells a map's playable size and its place in the map step by: four, so the building
/// lattice and every grid keep their places when it grows or shrinks.
const SIZE_STEP: u32 = 4;

/// A biome the picker offers: id, name, what it is about, its picture (a pack entry).
#[derive(Debug, Clone)]
pub struct BiomeInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub picture: Option<String>,
}

/// Map sizes to start from: (name, playable width and height, border), in cells.
const SIZES: [(&str, u32, u32); 4] = [
    ("Small", 160, 32),
    ("Medium", 224, 32),
    ("Large", 288, 32),
    ("Huge", 384, 48),
];

/// Times of day to start from: (name, hour).
const TIMES: [(&str, f64); 4] = [("Dawn", 6.5), ("Day", 12.0), ("Dusk", 18.0), ("Night", 0.0)];

/// Weather a map can have: (kind, name).
const WEATHER: [(WeatherKind, &str); 3] = [
    (WeatherKind::Clear, "None"),
    (WeatherKind::Rain, "Rain"),
    (WeatherKind::Snow, "Snow"),
];

/// The panel's state between frames: the size being set, the picture shown.
#[derive(Default)]
pub struct State {
    /// Playable width, height and border being set (before Apply).
    pub size: Option<[u32; 3]>,
    /// The map picture as shown, and when its file was last written.
    pub picture: Option<(std::time::SystemTime, egui::TextureHandle)>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("settings::State")
            .field("size", &self.size)
            .finish()
    }
}

impl Clone for State {
    fn clone(&self) -> Self {
        Self {
            size: self.size,
            picture: self.picture.clone(),
        }
    }
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(eyebrow(title));
    ui.add_space(4.0);
}

fn field(ui: &mut Ui, name: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(name).size(11.0).color(MUTED));
}

/// [`set`] for the other panels of the map.
pub(super) fn set_value(session: &Session, label: &str, pointer: &str, value: Value) -> Edit {
    set(session, label, pointer, value)
}

/// A setting of map.json at `pointer`, as one undo step (typing merges into one).
fn set(session: &Session, label: &str, pointer: &str, value: Value) -> Edit {
    let mut edit = step(
        session,
        label,
        vec![Command::Set {
            document: session.path("map.json"),
            pointer: pointer.into(),
            value,
            at: None,
        }],
    );
    edit.merge = Some(format!("{}{pointer}", session.root));
    edit
}

/// The panel. Returns the edits it made.
pub fn show(
    ui: &mut Ui,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&Docs>,
    package: Option<&Path>,
) -> Vec<Edit> {
    let mut edits = Vec::new();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // What is selected and gone (undone, deleted) is forgotten, whatever the tool;
            // the selection shows while Select is the tool, the map's settings otherwise.
            if let Some(map) = session.map.as_ref() {
                session
                    .blocks
                    .selection
                    .retain(|(kind, id)| super::selection_at(map, *kind, id).is_some());
            }
            use super::toolbar::{Category, Sub};
            match session.blocks.category {
                Category::Map => map_settings(ui, session, content, docs, package, &mut edits),
                Category::Debug => debug(ui, session),
                Category::Select | Category::Measure => {
                    select(ui, session, content, docs, &mut edits)
                }
                _ => match super::toolbar::sub(&session.blocks) {
                    Some(Sub::Lights) => {
                        super::strip::heading(ui, "Doodads", "Lights");
                        ui.add_space(6.0);
                        super::lights::budget_switch(ui, session);
                        ui.add_space(4.0);
                        if let Some(content) = content {
                            super::lights::panel(ui, session, content, docs, &mut edits);
                        }
                    }
                    Some(Sub::Patch) => {
                        super::patch::panel(ui, session, content, docs, &mut edits);
                    }
                    Some(Sub::Outlines) => super::outlines::panel(ui, session, &mut edits),
                    Some(Sub::Rivers) => super::rivers::panel(ui, session, &mut edits),
                    Some(Sub::Hills) => super::hills::panel(ui, session, &mut edits),
                    // The Ramp tool holding a ramp (a click on one): its panel.
                    Some(Sub::Ramps | Sub::Edges)
                        if session.blocks.tool == super::BlockTool::Ramp
                            && session.blocks.ramp_selected.is_some() =>
                    {
                        if let Some(index) = session.blocks.ramp_selected {
                            super::ramps::panel(ui, session, index, &mut edits);
                        }
                    }
                    Some(sub) => super::strip::panel(ui, session, sub),
                    None => {}
                },
            }
        });
    edits
}

fn map_settings(
    ui: &mut Ui,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&Docs>,
    package: Option<&Path>,
    edits: &mut Vec<Edit>,
) {
    let (Some(map), Some(docs)) = (session.map.clone(), docs) else {
        ui.label(RichText::new("Loading the map…").color(FAINT));
        return;
    };
    super::strip::heading(ui, "Map", "Settings");

    // --- Meta ----------------------------------------------------------------------
    section(ui, "Meta");
    field(ui, "Name");
    let mut name = docs.package["name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if ui
        .add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY))
        .changed()
    {
        edits.push(package_set(session, "Name", "/name", json!(name)));
    }
    field(ui, "Description");
    let mut description = docs.package["description"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if ui
        .add(
            egui::TextEdit::multiline(&mut description)
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        edits.push(package_set(
            session,
            "Description",
            "/description",
            json!(description),
        ));
    }
    field(ui, "Picture");
    picture(ui, session, package);
    ui.horizontal(|ui| {
        if ui
            .button("Draw again")
            .on_hover_text("Draws the map's picture from its ground, starts, amber and camps")
            .clicked()
        {
            session.blocks.write_picture = true;
        }
        if ui
            .button("Upload…")
            .on_hover_text("A picture of your own (PNG, JPEG or WebP), cut square")
            .clicked()
            && let Some(package) = package
            && let Some(file) = rfd::FileDialog::new()
                .add_filter("Image", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
        {
            match upload(&file, &package.join(&session.root)) {
                Ok(()) => session.blocks.settings.picture = None,
                Err(error) => session.error = Some(error),
            }
        }
    });

    // A campaign mission's computer players.
    crate::campaign::players::show(ui, session, docs, content, edits);

    // --- Size ----------------------------------------------------------------------
    section(ui, "Size");
    let area = map.playable_area();
    let border = area.x.min(area.z);
    let now = [area.width, area.height, border];
    let mut size = session.blocks.settings.size.unwrap_or(now);
    ui.horizontal_wrapped(|ui| {
        for (name, cells, border) in SIZES {
            let on = size == [cells, cells, border];
            if ui
                .selectable_label(on, name)
                .on_hover_text(format!("{cells} × {cells} playable, {border} border"))
                .clicked()
            {
                size = [cells, cells, border];
            }
        }
    });
    let number =
        |ui: &mut Ui, label: &str, value: &mut u32, range: std::ops::RangeInclusive<u32>| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(11.5).color(SOFT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::DragValue::new(value)
                            .range(range)
                            .speed(4.0)
                            .suffix(" cells"),
                    );
                });
            });
            *value -= *value % SIZE_STEP;
        };
    number(
        ui,
        "Playable width",
        &mut size[0],
        64..=canopy_content::map::MAX_MAP_SIZE - 64,
    );
    number(
        ui,
        "Playable height",
        &mut size[1],
        64..=canopy_content::map::MAX_MAP_SIZE - 64,
    );
    number(ui, "Border", &mut size[2], 0..=128);
    let total = total_size(size);
    // An untouched map says what it is (its border may be wider on some sides).
    ui.label(
        RichText::new(match total {
            _ if size == now => format!("{0} × {0} cells in all", map.size),
            Some(total) => format!("{total} × {total} cells in all (now {})", map.size),
            None => format!(
                "Too large: a map is at most {} cells across",
                canopy_content::map::MAX_MAP_SIZE
            ),
        })
        .size(11.0)
        .color(MUTED),
    );
    session.blocks.settings.size = (size != now).then_some(size);
    if size != now {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(total.is_some(), egui::Button::new("Apply"))
                .on_disabled_hover_text(format!(
                    "Too large: a map is at most {} cells across",
                    canopy_content::map::MAX_MAP_SIZE
                ))
                .clicked()
                && let Some(edit) = resize(session, docs, size)
            {
                edits.push(edit);
                session.blocks.settings.size = None;
            }
            if ui.button("Cancel").clicked() {
                session.blocks.settings.size = None;
            }
        });
    }

    // --- Visuals -------------------------------------------------------------------
    section(ui, "Visuals");
    field(ui, "Biome");
    if let Some(biome) = biome_picker(ui, session, map.biome()) {
        edits.push(set(session, "Biome", "/biome", json!(biome)));
    }
    let environment = map.landscape.as_ref().map(|l| l.environment.clone());
    let weather = environment
        .as_ref()
        .and_then(|e| e.weather.as_ref())
        .map_or(WeatherKind::Clear, |w| w.kind);
    let hour = environment.as_ref().map_or(12.0, |e| e.hour);
    let dynamic = environment.as_ref().is_none_or(|e| e.playing);
    let day_minutes = environment.as_ref().and_then(|e| e.day_minutes);
    let mut next = (weather, hour, dynamic, day_minutes);
    field(ui, "Weather");
    ui.horizontal_wrapped(|ui| {
        for (kind, name) in WEATHER {
            if ui.selectable_label(weather == kind, name).clicked() {
                next.0 = kind;
            }
        }
    });
    field(ui, "Time of day");
    ui.horizontal_wrapped(|ui| {
        for (name, at) in TIMES {
            if ui
                .selectable_label((hour - at).abs() < 0.01, name)
                .clicked()
            {
                next.1 = at;
            }
        }
    });
    let mut h = next.1 as f32;
    if ui
        .add(
            egui::Slider::new(&mut h, 0.0..=23.75)
                .step_by(0.25)
                .custom_formatter(|v, _| {
                    format!("{:02}:{:02}", v as u32, ((v.fract()) * 60.0).round() as u32)
                }),
        )
        .changed()
    {
        next.1 = f64::from(h);
    }
    ui.checkbox(&mut next.2, "Time passes")
        .on_hover_text("The day goes on from this hour during the match; off, it stays");
    if next.2 {
        field(ui, "Day length");
        let mut minutes = next.3.unwrap_or(DAY_MINUTES) as f32;
        let response = ui
            .add(
                egui::Slider::new(&mut minutes, 1.0..=MAX_DAY_MINUTES as f32)
                    .logarithmic(true)
                    .step_by(1.0)
                    .custom_formatter(|v, _| format!("{v:.0} min a day"))
                    .custom_parser(|s| s.split_whitespace().next()?.parse().ok()),
            )
            .on_hover_text(
                "Minutes of match time a whole day takes (the game's ten unless set): \
                 a long day turns slowly from dusk to night",
            );
        if response.changed() {
            next.3 = (f64::from(minutes) != DAY_MINUTES).then_some(f64::from(minutes));
        }
        let hours = 24.0 / next.3.unwrap_or(DAY_MINUTES);
        ui.weak(format!("{hours:.2} hours pass a minute"));
    }
    if next != (weather, hour, dynamic, day_minutes) {
        // Only the fields that changed: the atmosphere and the map's own fog stay as
        // they are.
        let mut fields = vec![
            ("hour", Some(json!(next.1))),
            ("playing", Some(json!(next.2))),
        ];
        if next.0 != weather {
            fields.push((
                "weather",
                (next.0 != WeatherKind::Clear).then(|| json!({"kind": next.0})),
            ));
        }
        if next.3 != day_minutes {
            fields.push(("dayMinutes", next.3.map(|m| json!(m))));
        }
        edits.push(environment_edit(session, docs, "Weather and time", &fields));
    }
    field(ui, "Atmosphere");
    let current = environment.as_ref().and_then(|e| e.atmosphere.clone());
    if let Some(chosen) = atmosphere_picker(ui, session, current.as_deref()) {
        edits.push(environment_edit(
            session,
            docs,
            "Atmosphere",
            &[("atmosphere", chosen.map(Value::String))],
        ));
    }
    // The biome's ground layers at their scale (D171), last: what the panel lays out
    // above stays where it was.
    ui.add_space(6.0);
    if ui
        .button("Ground textures…")
        .on_hover_text("The biome's layers: their textures, scale and tint")
        .clicked()
    {
        session.blocks.open_ground = true;
    }

    field(ui, "Water");
    let current = environment.as_ref().and_then(|e| e.water.clone());
    if let Some(chosen) = water_picker(ui, session, current.as_deref()) {
        edits.push(environment_edit(
            session,
            docs,
            "Water",
            &[("water", chosen.map(Value::String))],
        ));
    }

    // --- Tech (a campaign mission's) -------------------------------------------------
    if session.mission.as_ref().is_some_and(|m| m.step.is_some()) {
        section(ui, "Tech");
        let on = session.blocks.view == super::View::Tech;
        if super::strip::toggle(ui, crate::icons::Icon::Tech, "Tech graph   U", on)
            .on_hover_text(
                "What the player may build, train and research in this mission, and in the campaign's others",
            )
            .clicked()
        {
            let next = session.blocks.toggle(super::View::Tech);
            session.blocks.set_view(next);
            session.stale = true;
        }
    }

    // --- Symmetry ----------------------------------------------------------------------
    section(ui, "Symmetry   Y");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let (rect, _) = ui.allocate_exact_size(vec2(20.0, 22.0), Sense::hover());
        let mirrored = session.blocks.symmetry != super::Symmetry::None;
        crate::icons::paint(
            ui.painter(),
            crate::icons::square(rect.center(), 16.0),
            crate::icons::Icon::Symmetry,
            if mirrored { ACCENT_TEXT } else { MUTED },
        );
        for symmetry in super::Symmetry::ALL {
            if ui
                .selectable_label(session.blocks.symmetry == symmetry, symmetry.name())
                .clicked()
            {
                session.blocks.symmetry = symmetry;
            }
        }
    });
    ui.label(
        RichText::new("Every tool's edits and placements are made in the mirror too.")
            .size(11.0)
            .color(MUTED),
    );

    // --- Script --------------------------------------------------------------------------
    section(ui, "Script");
    super::script::section(ui, session, docs, edits);
}

/// Debug's panel: the views and overlays for checking the map.
fn debug(ui: &mut Ui, session: &mut Session) {
    super::strip::heading(ui, "Debug", "Views and overlays");
    section(ui, "Views");
    let pathing = session.blocks.view == super::View::Pathing;
    if super::strip::toggle(ui, crate::icons::Icon::Pathing, "Pathing   H", pathing)
        .on_hover_text("Green where ground units can walk, grey where they cannot")
        .clicked()
    {
        let next = session.blocks.toggle(super::View::Pathing);
        session.blocks.set_view(next);
        session.stale = true;
    }
    let lights = &mut session.blocks.lights;
    if super::strip::toggle(
        ui,
        crate::icons::Icon::Light,
        "Lights with every tool   Shift L",
        lights.shown,
    )
    .on_hover_text("Each placed light with its reach, whatever the tool")
    .clicked()
    {
        lights.shown = !lights.shown;
    }
    let mut panels = super::Panels::get(ui.ctx());
    if super::strip::toggle(
        ui,
        crate::icons::Icon::Minimap,
        "Minimap   M",
        panels.minimap,
    )
    .on_hover_text("The whole map from above; click it to look there")
    .clicked()
    {
        panels.minimap = !panels.minimap;
        panels.set(ui.ctx());
    }
    section(ui, "Reference picture   I");
    super::reference::contents(ui, session);
}

/// Select's panel: how to select with nothing selected; else what is selected, how to
/// turn, snap and delete it, and its fields.
fn select(
    ui: &mut Ui,
    session: &mut Session,
    content: Option<&canopy_content::Content>,
    docs: Option<&Docs>,
    edits: &mut Vec<Edit>,
) {
    let items = session.blocks.selection.clone();
    if items.is_empty()
        && let Some(index) = session.blocks.ramp_selected
    {
        super::ramps::panel(ui, session, index, edits);
        return;
    }
    let measuring = super::layout::measuring(&session.blocks);
    if items.is_empty() {
        if measuring {
            super::strip::heading(ui, "Layout", "Measure");
            ui.label(
                RichText::new(
                    "Select places to measure the walk between them; one alone, its walk to every start.",
                )
                .size(11.5)
                .color(MUTED),
            );
            hero_speed(ui, content);
        } else {
            super::strip::heading(ui, "Select", "Nothing selected");
        }
        ui.label(
            RichText::new(
                "Click a start, unit, building, prop, camera or ramp; drag a box round several; Shift adds or removes.",
            )
            .size(11.5)
            .color(MUTED),
        );
        section(ui, "Keys");
        for (keys, what) in [
            ("Q  E", "Turn 15°; Shift a quarter turn"),
            ("Arrows", "Nudge a block; Shift a cell"),
            ("Delete", "Remove"),
        ] {
            ui.horizontal(|ui| {
                ui.label(RichText::new(keys).monospace().size(11.0).color(SOFT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(what).size(11.5).color(MUTED));
                });
            });
        }
        ui.add_space(8.0);
        super::strip::precision(ui, session);
        return;
    }
    if measuring {
        measures(ui, session, content);
    }
    // What to do with it: turn, delete, how it snaps.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let time = ui.input(|i| i.time);
        for (label, by, hint) in [
            ("⟲ Turn", -15.0, "Turn left 15° (Q); Shift Q a quarter turn"),
            ("Turn ⟳", 15.0, "Turn right 15° (E); Shift E a quarter turn"),
        ] {
            if ui.button(label).on_hover_text(hint).clicked()
                && let Some(edit) = super::turn_selection(session, content, docs, by, time)
            {
                edits.push(edit);
            }
        }
        if ui
            .button("Delete")
            .on_hover_text("Remove it (Delete)")
            .clicked()
            && let Some(docs) = docs
        {
            let commands = crate::map::view::delete_all(session, docs, &items);
            if !commands.is_empty() {
                edits.push(step(session, "Delete", commands));
                session.blocks.selection.clear();
            }
        }
    });
    super::strip::precision(ui, session);
    ui.add_space(10.0);
    if let Some(content) = content {
        selection(ui, session, content, docs, edits);
    }
}

/// The hero speed Measure's walk times are taken at.
fn hero_speed(ui: &mut Ui, content: Option<&canopy_content::Content>) {
    let text = match content.and_then(super::layout::hero_speed) {
        Some(v) => format!("Walk times at a hero's speed, {v:.1} m/s."),
        None => "No hero walks: no walk times.".to_string(),
    };
    ui.label(RichText::new(text).size(11.5).color(FAINT));
}

/// Measure's walks between what is selected: from, to, length and walk time.
fn measures(ui: &mut Ui, session: &Session, content: Option<&canopy_content::Content>) {
    super::strip::heading(ui, "Layout", "Measure");
    let walks = session.blocks.layout.measured();
    if walks.is_empty() {
        ui.label(RichText::new("Measuring…").size(11.5).color(MUTED));
    }
    let speed = content.and_then(super::layout::hero_speed);
    for (from, to, metres, _) in &walks {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{from} → {to}"))
                    .size(11.5)
                    .color(SOFT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(super::layout::walk_label(*metres, speed))
                        .size(11.5)
                        .color(TEXT),
                );
            });
        });
    }
    hero_speed(ui, content);
    ui.add_space(10.0);
}

/// An atmosphere the picker offers: id, name, what it is about.
#[derive(Debug, Clone, PartialEq)]
pub struct AtmosphereInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Its sky, sun and lower hemisphere colours, linear (none where it takes its base's).
    pub colors: [Option<[f32; 3]>; 3],
}

/// An atmosphere's swatch in `rect`: its sky fading into the light from below, its sun.
fn atmosphere_swatch(ui: &Ui, rect: egui::Rect, atmosphere: Option<&AtmosphereInfo>) {
    let display = |c: [f32; 3]| {
        let s = |v: f32| {
            (canopy_render::environment::linear_to_srgb(v.clamp(0.0, 1.0)) * 255.0).round() as u8
        };
        Color32::from_rgb(s(c[0]), s(c[1]), s(c[2]))
    };
    let [sky, sun, lower] = atmosphere.map_or([None; 3], |a| a.colors);
    let (Some(sky), Some(lower)) = (sky, lower) else {
        super::gallery::sign(ui, rect, crate::icons::Icon::Atmosphere);
        return;
    };
    let mut mesh = egui::Mesh::default();
    let (top, bottom) = (display(sky), display(lower));
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
    if let Some(sun) = sun {
        let at = rect.lerp_inside(vec2(0.68, 0.34));
        let r = rect.width() * 0.16;
        ui.painter()
            .circle_filled(at, r * 1.8, display(sun).gamma_multiply(0.25));
        ui.painter().circle_filled(at, r, display(sun));
    }
    ui.painter().rect_stroke(
        rect,
        4,
        egui::Stroke::new(1.0, Color32::from_black_alpha(80)),
        egui::StrokeKind::Inside,
    );
}

/// One undo step setting (or, for `None`, removing) fields of the map's
/// `landscape.environment`, creating it when the map has none.
pub(crate) fn environment_edit(
    session: &Session,
    docs: &Docs,
    label: &str,
    fields: &[(&str, Option<Value>)],
) -> Edit {
    let document = session.path("map.json");
    let environment = docs
        .map
        .pointer("/landscape/environment")
        .filter(|v| v.is_object());
    let commands = if let Some(environment) = environment {
        fields
            .iter()
            .filter_map(|(name, value)| {
                let pointer = format!("/landscape/environment/{name}");
                match value {
                    Some(value) => Some(Command::Set {
                        document: document.clone(),
                        pointer,
                        value: value.clone(),
                        at: None,
                    }),
                    None => environment.get(*name).map(|_| Command::Remove {
                        document: document.clone(),
                        pointer,
                    }),
                }
            })
            .collect()
    } else {
        let mut environment = json!({"hour": 12.0, "playing": true});
        for (name, value) in fields {
            if let Some(value) = value {
                environment[*name] = value.clone();
            }
        }
        let (pointer, value) = if docs.map.get("landscape").is_some_and(Value::is_object) {
            ("/landscape/environment", environment)
        } else {
            ("/landscape", json!({"environment": environment}))
        };
        vec![Command::Set {
            document,
            pointer: pointer.into(),
            value,
            at: None,
        }]
    };
    let mut edit = step(session, label, commands);
    edit.merge = Some(format!("{}/landscape/environment {label}", session.root));
    edit
}

/// The water picker (D171): the biome's own water, or any water profile of the packages
/// (still pond, breezy lake), each with its preview. Returns the choice when it changed
/// (`Some(None)`: back to the biome's own).
fn water_picker(
    ui: &mut Ui,
    session: &mut Session,
    current: Option<&str>,
) -> Option<Option<String>> {
    let biome = session.map.as_ref().map_or_else(
        || canopy_content::map::DEFAULT_BIOME.to_string(),
        |m| m.biome().to_string(),
    );
    let mut items: Vec<(Option<String>, String, Option<String>)> =
        vec![(None, "The biome's own".to_string(), None)];
    items.extend(
        session
            .blocks
            .waters
            .iter()
            .map(|(id, name)| (Some(id.clone()), name.clone(), Some(id.clone()))),
    );
    let palette = &mut session.blocks.palette;
    let current = current.map(str::to_string);
    super::gallery::picture_dropdown(ui, "Water", &current, &items, |ui, r, id| {
        let key = crate::previews::water(id.as_deref().unwrap_or(&format!("biome.{biome}")));
        if !super::gallery::image(ui, r, palette.preview(ui.ctx(), &key)) {
            super::gallery::sign(ui, r, crate::icons::Icon::Wave);
        }
    })
}

/// The atmosphere picker: the biome's own, or any atmosphere of the packages. Returns
/// the choice when it changed (`Some(None)`: back to the biome's own).
fn atmosphere_picker(
    ui: &mut Ui,
    session: &mut Session,
    current: Option<&str>,
) -> Option<Option<String>> {
    let atmospheres = session.blocks.atmospheres.clone();
    let shown = current.and_then(|c| atmospheres.iter().find(|a| a.id == c));
    // The biome's own: the atmosphere named for it.
    let biome = session.map.as_ref().map_or_else(
        || canopy_content::map::DEFAULT_BIOME.to_string(),
        |m| m.biome().to_string(),
    );
    let own = atmospheres
        .iter()
        .find(|a| a.id == format!("atmosphere.{biome}"));
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Atmosphere"));
    ui.painter().rect(
        rect,
        7,
        if response.hovered() { RAISED } else { SELECTED },
        egui::Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    let name = match (current, shown) {
        (None, _) => "The biome's own".to_string(),
        (Some(_), Some(a)) => a.name.clone(),
        (Some(id), None) => id.to_string(),
    };
    let swatch = egui::Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(32.0, 32.0));
    atmosphere_swatch(ui, swatch, shown.or(own));
    let text = egui::Rect::from_min_max(egui::pos2(swatch.right() + 8.0, rect.top()), rect.max);
    ui.painter().text(
        text.left_top() + vec2(0.0, 7.0),
        egui::Align2::LEFT_TOP,
        name,
        egui::FontId::proportional(13.0),
        TEXT,
    );
    if let Some(a) = shown.or(own) {
        describe(ui, text.shrink2(vec2(2.0, 0.0)), &a.description);
    }
    let mut chosen = None;
    egui::Popup::from_toggle_button_response(&response)
        .align(egui::RectAlign::LEFT_START)
        .gap(8.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(300.0);
            egui::ScrollArea::vertical()
                .max_height(520.0)
                .show(ui, |ui| {
                    if ui
                        .selectable_label(current.is_none(), "The biome's own")
                        .clicked()
                    {
                        chosen = Some(None);
                        ui.close();
                    }
                    for a in &atmospheres {
                        let (rect, row) = ui.allocate_exact_size(vec2(300.0, 46.0), Sense::click());
                        row.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &a.name)
                        });
                        let on = current == Some(a.id.as_str());
                        if on || row.hovered() {
                            ui.painter()
                                .rect_filled(rect, 6, if on { SELECTED } else { RAISED });
                        }
                        let swatch =
                            egui::Rect::from_min_size(rect.min + vec2(6.0, 7.0), vec2(32.0, 32.0));
                        atmosphere_swatch(ui, swatch, Some(a));
                        let text = egui::Rect::from_min_max(
                            egui::pos2(swatch.right() + 8.0, rect.top()),
                            rect.max,
                        );
                        ui.painter().text(
                            text.left_top() + vec2(0.0, 5.0),
                            egui::Align2::LEFT_TOP,
                            &a.name,
                            egui::FontId::proportional(13.0),
                            TEXT,
                        );
                        describe(ui, text.shrink2(vec2(2.0, 0.0)), &a.description);
                        let row = if a.description.is_empty() {
                            row
                        } else {
                            row.on_hover_text(&a.description)
                        };
                        if row.clicked() {
                            chosen = Some(Some(a.id.clone()));
                            ui.close();
                        }
                    }
                });
        });
    chosen.filter(|c| c.as_deref() != current)
}

/// An atmosphere's description on one line along the bottom of `rect`, cut to fit.
fn describe(ui: &Ui, rect: egui::Rect, description: &str) {
    let mut job = egui::text::LayoutJob::simple_singleline(
        description.to_string(),
        egui::FontId::proportional(11.0),
        MUTED,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        egui::pos2(rect.left(), rect.bottom() - 7.0 - galley.size().y),
        galley,
        MUTED,
    );
}

/// A setting of package.json at `pointer` (its name, its description).
fn package_set(session: &Session, label: &str, pointer: &str, value: Value) -> Edit {
    let mut edit = step(
        session,
        label,
        vec![Command::Set {
            document: session.path("package.json"),
            pointer: pointer.into(),
            value,
            at: None,
        }],
    );
    edit.merge = Some(format!("{}/package{pointer}", session.root));
    edit
}

/// The map picture (`preview.webp`), loaded again when its file changes.
fn picture(ui: &mut Ui, session: &mut Session, package: Option<&Path>) {
    let file = package.map(|p| p.join(&session.root).join("preview.webp"));
    let written = file
        .as_ref()
        .and_then(|f| std::fs::metadata(f).ok())
        .and_then(|m| m.modified().ok());
    let stale = match (&session.blocks.settings.picture, written) {
        (Some((at, _)), Some(written)) => *at != written,
        (None, Some(_)) => true,
        _ => false,
    };
    if stale
        && let (Some(file), Some(written)) = (&file, written)
        && let Ok(image) = image::open(file)
    {
        let image = image.to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let texture = ui.ctx().load_texture(
            format!("map-picture/{}", session.root),
            egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
            egui::TextureOptions::LINEAR,
        );
        session.blocks.settings.picture = Some((written, texture));
    }
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, width), Sense::click());
    match &session.blocks.settings.picture {
        Some((_, texture)) => {
            egui::Image::from_texture((texture.id(), rect.size()))
                .corner_radius(6)
                .paint_at(ui, rect);
        }
        None => {
            ui.painter().rect_filled(rect, 6, RAISED);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "No picture yet: click to draw it",
                egui::FontId::proportional(12.0),
                FAINT,
            );
        }
    }
    if response
        .on_hover_text("Click to draw the picture again")
        .clicked()
    {
        session.blocks.write_picture = true;
    }
}

/// Writes `file` (any picture) as the map's `preview.webp` in `dir`: cut to a square
/// from its middle, 512 pixels across.
fn upload(file: &Path, dir: &Path) -> Result<(), String> {
    let image = image::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let side = image.width().min(image.height());
    let square = image.crop_imm(
        (image.width() - side) / 2,
        (image.height() - side) / 2,
        side,
        side,
    );
    let picture = square
        .resize_exact(
            crate::map::preview::SIZE,
            crate::map::preview::SIZE,
            image::imageops::FilterType::Lanczos3,
        )
        .to_rgba8();
    let bytes = crate::map::preview::webp(&picture)?;
    // A new map's folder is written only when it is first saved.
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("preview.webp"), bytes).map_err(|e| e.to_string())
}

/// The biome picker: the current biome's picture and name, opening every biome with its
/// picture and what it is about. Returns the biome chosen.
fn biome_picker(ui: &mut Ui, session: &mut Session, current: &str) -> Option<String> {
    let biomes = session.blocks.biomes.clone();
    let palette = &mut session.blocks.palette;
    let shown = biomes.iter().find(|b| b.id == current);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 56.0), Sense::click());
    let hovered = response.hovered();
    ui.painter().rect(
        rect,
        7,
        if hovered { RAISED } else { SELECTED },
        egui::Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    let thumb = egui::Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(44.0, 44.0));
    biome_picture(ui, palette, thumb, shown);
    ui.painter().text(
        egui::pos2(thumb.right() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        shown.map_or(current, |b| b.name.as_str()),
        egui::FontId::proportional(13.0),
        TEXT,
    );
    let mut chosen = None;
    egui::Popup::from_toggle_button_response(&response)
        .align(egui::RectAlign::LEFT_START)
        .gap(8.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(320.0);
            for biome in &biomes {
                let (rect, response) = ui.allocate_exact_size(vec2(320.0, 132.0), Sense::click());
                let on = biome.id == current;
                if on || response.hovered() {
                    ui.painter()
                        .rect_filled(rect, 8, if on { SELECTED } else { RAISED });
                }
                let image =
                    egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(116.0, 116.0));
                biome_picture(ui, palette, image, Some(biome));
                let text = egui::Rect::from_min_max(
                    egui::pos2(image.right() + 12.0, rect.top() + 10.0),
                    rect.max - vec2(8.0, 8.0),
                );
                ui.painter().text(
                    text.left_top(),
                    egui::Align2::LEFT_TOP,
                    &biome.name,
                    egui::FontId::proportional(14.0),
                    TEXT,
                );
                let job = egui::text::LayoutJob::simple(
                    biome.description.clone(),
                    egui::FontId::proportional(11.5),
                    SOFT,
                    text.width(),
                );
                let galley = ui.painter().layout_job(job);
                ui.painter()
                    .galley(text.left_top() + vec2(0.0, 22.0), galley, SOFT);
                if response.clicked() {
                    chosen = Some(biome.id.clone());
                    ui.close();
                }
            }
        });
    chosen.filter(|b| b != current)
}

fn biome_picture(ui: &Ui, palette: &mut Palette, rect: egui::Rect, biome: Option<&BiomeInfo>) {
    match biome
        .and_then(|b| b.picture.as_deref())
        .and_then(|p| palette.icon(ui.ctx(), p))
    {
        Some(texture) => {
            egui::Image::from_texture((texture, rect.size()))
                .corner_radius(6)
                .paint_at(ui, rect);
        }
        None => {
            ui.painter().rect_filled(rect, 6, RAISED);
        }
    }
}

/// Cells across in all for playable `width` × `height` with `border` round it: the next
/// multiple of 32, or none past the largest map.
fn total_size([width, height, border]: [u32; 3]) -> Option<u32> {
    let total = (width.max(height) + 2 * border).div_ceil(32) * 32;
    canopy_content::map::valid_size(total.max(128)).then_some(total.max(128))
}

/// The commands that give the map a playable area of `width` × `height` with `border`
/// round it: the map grows or shrinks round its playable area, keeping its blocks and
/// everything on them where they stand on the old playable area (new ground inside, forest
/// in the border), as one undo step.
fn resize(session: &Session, docs: &Docs, size: [u32; 3]) -> Option<Edit> {
    let map = session.map.as_ref()?;
    let old = Blocks::of(&map.authoring.terrain)?.ok()?;
    let total = total_size(size)?;
    let [width, height, _] = size;
    let snap = |v: u32| v - v % SIZE_STEP;
    let (x, z) = (snap((total - width) / 2), snap((total - height) / 2));
    let area = map.playable_area();
    // How far everything moves (whole steps, so the building lattice holds).
    let (dx, dz) = (
        i64::from(x) - i64::from(area.x),
        i64::from(z) - i64::from(area.z),
    );
    let (cx, cz) = (dx as i32, dz as i32);
    let mut blocks = Blocks::flat(total);
    let side = blocks.side as i32;
    let halo = MAP_HALO as i32;
    // The base layer under the outlines (D191) moves; the outlines are laid on it again.
    let mut under = old.clone();
    if let Some(base) = old.base.clone().filter(|b| b.len() == old.columns.len()) {
        under.columns = base;
    }
    for column_z in 0..side {
        for column_x in 0..side {
            let (ox, oz) = (column_x - cx, column_z - cz);
            let block = match under.get(ox, oz) {
                Some(block) => block,
                None => {
                    // New ground: open inside the playable area, forest in the border.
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
                }
            };
            blocks.set(column_x, column_z, block);
        }
    }
    // The ramps (D160) move with the ground; those left outside go.
    blocks.ramps = old
        .ramps
        .iter()
        .map(|r| canopy_content::map::ramp::Ramp {
            x: r.x + dx as i32,
            z: r.z + dz as i32,
            ..*r
        })
        .filter(|r| r.x >= 0 && r.z >= 0 && r.x <= total as i32 && r.z <= total as i32)
        .collect();
    // The outlines (D191) move with the ground; those left off the map go.
    let reach = (-(MAP_HALO as f32))..=(total + MAP_HALO) as f32;
    blocks.outlines = old
        .outlines
        .iter()
        .map(|o| canopy_content::map::outline::Outline {
            points: o
                .points
                .iter()
                .map(|p| [p[0] + dx as f32, p[1] + dz as f32])
                .collect(),
            ..o.clone()
        })
        .filter(|o| o.points.iter().flatten().all(|v| reach.contains(v)))
        .collect();
    // Their lakes and ramps go with them (keyed by the outline, along its curve); rivers
    // and hills move with the ground, those left off the map go.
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
    let terrain = blocks.terrain(total);
    let (span, vertices) = (terrain.span(), terrain.vertices());
    let map_doc = session.path("map.json");
    let set = |document: &str, pointer: &str, value: Value| Command::Set {
        document: document.to_string(),
        pointer: pointer.into(),
        value,
        at: None,
    };
    let (fx, fz) = (dx as f64, dz as f64);
    let inside =
        |px: f64, pz: f64| px >= 0.0 && pz >= 0.0 && px < f64::from(total) && pz < f64::from(total);
    let shifted = |list: &Value, f: &dyn Fn(&Value) -> Option<Value>| -> Value {
        Value::Array(
            list.as_array()
                .into_iter()
                .flatten()
                .filter_map(f)
                .collect(),
        )
    };
    let num = |v: &Value| v.as_f64().unwrap_or(0.0);
    let entities = shifted(&docs.map["entities"], &|e| {
        let (px, pz) = (num(&e["position"]["x"]) + fx, num(&e["position"]["y"]) + fz);
        inside(px, pz).then(|| {
            let mut e = e.clone();
            e["position"] = json!({"x": px, "y": pz});
            e
        })
    });
    let kept: Vec<String> = entities
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["id"].as_str().map(str::to_string))
        .collect();
    let starts = shifted(&docs.map["playerStarts"], &|s| {
        let (px, pz) = (num(&s["x"]) + fx, num(&s["z"]) + fz);
        inside(px, pz).then(|| {
            let mut s = s.clone();
            s["x"] = json!(px);
            s["z"] = json!(pz);
            s
        })
    });
    // Bases (D167) move with the ground; one whose hall spot leaves the map goes.
    let bases = shifted(&docs.map["bases"], &|b| {
        let (px, pz) = (num(&b["x"]) + fx, num(&b["z"]) + fz);
        inside(px, pz).then(|| {
            let mut b = b.clone();
            b["x"] = json!(px);
            b["z"] = json!(pz);
            b
        })
    });
    let camps = shifted(&docs.map["camps"], &|c| {
        let members: Vec<Value> = c["members"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m.as_str().is_some_and(|m| kept.iter().any(|k| k == m)))
            .cloned()
            .collect();
        (!members.is_empty()).then(|| {
            let mut c = c.clone();
            c["members"] = Value::Array(members);
            c["home"] = json!({"x": num(&c["home"]["x"]) + fx, "y": num(&c["home"]["y"]) + fz});
            c
        })
    });
    let objects = shifted(&docs.scenery["objects"], &|o| {
        let (px, pz) = (num(&o["x"]) + fx, num(&o["z"]) + fz);
        inside(px, pz).then(|| {
            let mut o = o.clone();
            o["x"] = json!(px);
            o["z"] = json!(pz);
            o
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
        set(&map_doc, "/entities", entities),
        set(&map_doc, "/playerStarts", starts),
        set(&map_doc, "/camps", camps),
        set(&session.path("scenery.json"), "/objects", objects),
        set(&map_doc, "/bases", bases),
        grid("heights", Sample::F32, vertices, &terrain.heights.0),
        grid(
            "water-heights",
            Sample::F32,
            vertices,
            &terrain.water_heights.0,
        ),
        grid("water-flow", Sample::Rgba8, span, &terrain.water_flow.0),
    ];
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
    if !old.curves.is_empty() {
        let document = session.path(canopy_content::map::package::CURVES_FILE);
        commands.push(if terrain.curves.is_empty() {
            Command::Delete { document }
        } else {
            set(
                &document,
                "",
                serde_json::to_value(&terrain.curves).unwrap_or_default(),
            )
        });
    }
    if !old.ramps.is_empty() {
        let document = session.path(canopy_content::map::package::RAMPS_FILE);
        commands.push(if terrain.ramps.is_empty() {
            Command::Delete { document }
        } else {
            set(&document, "/ramps", json!(terrain.ramps))
        });
    }
    if !old.outlines.is_empty() {
        let document = session.path(canopy_content::map::package::OUTLINES_FILE);
        commands.push(if terrain.outlines.is_empty() {
            Command::Delete { document }
        } else {
            set(&document, "/outlines", json!(terrain.outlines))
        });
    }
    if old.has_layers() {
        use canopy_content::map::package::BLOCKS_BASE_FILE;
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
    let mut edit = step(session, "Map size", commands);
    edit.merge = None;
    Some(edit)
}

/// What the selection is: one thing in full, several counted; a placement's turn, drops
/// and wares and a scenery object's turn and scale are edited here.
fn selection(
    ui: &mut Ui,
    session: &mut Session,
    content: &canopy_content::Content,
    docs: Option<&Docs>,
    edits: &mut Vec<Edit>,
) {
    let Some(map) = session.map.clone() else {
        return;
    };
    let items = session.blocks.selection.clone();
    if items.len() > 1 {
        ui.label(
            RichText::new(format!("{} selected", items.len()))
                .size(15.0)
                .color(TEXT)
                .strong(),
        );
        let count = |kind: Picked| items.iter().filter(|(k, _)| *k == kind).count();
        for (kind, name) in [
            (Picked::Base, "bases"),
            (Picked::Start, "starts"),
            (Picked::Entity, "units, buildings and nodes"),
            (Picked::Object, "scenery"),
            (Picked::Camera, "cameras"),
        ] {
            let n = count(kind);
            if n > 0 {
                ui.label(RichText::new(format!("{n} {name}")).color(SOFT));
            }
        }
        return;
    }
    let Some((kind, id)) = items.first() else {
        return;
    };
    let row = |ui: &mut Ui, name: &str, value: String| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).size(11.5).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(value).size(12.0).color(TEXT));
            });
        });
    };
    let cell = |x: f64, z: f64| format!("{x} , {z}");
    match kind {
        Picked::Camera => super::cameras::panel(ui, session, id, edits),
        Picked::Base => super::bases::panel(ui, session, content, docs, id, edits),
        Picked::Start => {
            let Some(start) = map
                .player_starts
                .iter()
                .find(|s| s.player.to_string() == *id)
            else {
                return;
            };
            header(
                ui,
                session,
                content,
                None,
                &format!("Start of player {}", start.player),
            );
            section(ui, "Start");
            row(ui, "Player", start.player.to_string());
            let race = content
                .rules
                .races
                .values()
                .find(|r| {
                    r.starting_setup
                        .as_ref()
                        .is_some_and(|s| s.id.as_str() == start.setup)
                })
                .map_or(start.setup.clone(), |r| r.name.clone());
            row(ui, "Race", race);
            row(ui, "Cell", cell(start.x, start.z));
            row(ui, "Facing", format!("{}°", start.rotation.unwrap_or(0)));
        }
        Picked::Entity => {
            let Some(entity) = map.entities.iter().find(|e| e.id == *id) else {
                return;
            };
            let definition = content.definition(entity.definition.as_str());
            let name = definition.map_or(entity.definition.to_string(), |d| d.name.clone());
            let icon = definition.map(|d| format!("{}/image.png", d.icon.as_str()));
            header(ui, session, content, icon, &name);
            section(ui, "Placement");
            row(ui, "Id", entity.id.clone());
            let kind = definition.map_or("", |d| d.kind.name());
            let kind = if definition.is_some_and(catalog::is_mine) {
                "mine"
            } else {
                kind
            };
            row(ui, "Kind", kind.to_string());
            row(
                ui,
                "Owner",
                match entity.owner {
                    canopy_content::placement::Owner::Player(p) => format!("Player {}", p + 1),
                    canopy_content::placement::Owner::Nobody => "No one".into(),
                },
            );
            row(ui, "Cell", cell(entity.position.x, entity.position.y));
            row(ui, "Facing", format!("{}°", entity.rotation));
            // Its place in map.json's entities, which edits address.
            let index = docs.and_then(|d| {
                d.map["entities"]
                    .as_array()?
                    .iter()
                    .position(|e| e["id"].as_str() == Some(entity.id.as_str()))
            });
            if let Some(index) = index {
                super::features::turn(ui, session, content, index, entity, edits);
            }
            if let Some(f) = definition.and_then(|d| d.footprint.as_ref()) {
                row(ui, "Footprint", format!("{} × {} cells", f.width, f.depth));
            }
            if let Some(state) = &entity.initial_state {
                if let Some(amount) = state.amount {
                    row(ui, "Amount", amount.to_string());
                }
                if let Some(health) = state.health {
                    row(ui, "Health", health.to_string());
                }
                if let Some(experience) = state.experience {
                    row(ui, "Experience", experience.to_string());
                }
                if let Some(construction) = &state.construction {
                    row(
                        ui,
                        "Construction",
                        format!("{construction:?}").to_lowercase(),
                    );
                }
                let drops = definition.is_some_and(|d| d.breakable.is_some());
                for (item, count) in state.inventory.iter().flatten().filter(|_| !drops) {
                    let name = content
                        .definition(item.as_str())
                        .map_or(item.to_string(), |d| d.name.clone());
                    row(ui, &name, count.to_string());
                }
            }
            if let Some(level) = definition.and_then(|d| d.level) {
                row(ui, "Level", level.to_string());
            }
            if let (Some(index), Some(definition)) = (index, definition) {
                super::features::show(ui, session, content, index, entity, definition, edits);
            }
            if let Some(camp) = map.camps.iter().find(|c| c.members.iter().any(|m| m == id)) {
                section(ui, "Camp");
                row(ui, "Camp", camp.id.clone());
                row(ui, "Creeps", camp.members.len().to_string());
                let levels: u32 = camp
                    .members
                    .iter()
                    .filter_map(|m| map.entities.iter().find(|e| &e.id == m))
                    .filter_map(|e| content.definition(e.definition.as_str())?.level)
                    .sum();
                row(ui, "Levels in all", levels.to_string());
                row(ui, "Home", cell(camp.home.x, camp.home.y));
                row(ui, "Aggro range", format!("{} cells", camp.aggro_range));
                row(ui, "Leash", format!("{} cells", camp.leash));
                if let Some(pool) = &camp.loot_pool {
                    row(ui, "Loot", pool.to_string());
                }
            }
        }
        Picked::Object => {
            let Some(object) = map.authoring.objects.iter().find(|o| o.id == *id) else {
                return;
            };
            let name = session
                .blocks
                .catalog
                .find(&super::Placing::Scenery(object.asset.clone()))
                .map_or(object.asset.clone(), |e| e.name.clone());
            header(ui, session, content, None, &name);
            section(ui, "Scenery");
            row(ui, "Id", object.id.clone());
            row(ui, "Piece", object.asset.clone());
            row(ui, "Cell", cell(object.x, object.z));
            // Its place in scenery.json's objects, which edits address, and its values
            // there (the document is ahead of the loaded map while a number is dragged).
            let placed = docs.and_then(|d| {
                d.scenery["objects"]
                    .as_array()?
                    .iter()
                    .enumerate()
                    .find(|(_, o)| o["id"].as_str() == Some(object.id.as_str()))
            });
            let Some((index, o)) = placed else {
                row(ui, "Turn", format!("{:.0}°", object.yaw.to_degrees()));
                row(ui, "Scale", format!("{:.2}", object.scale));
                return;
            };
            // Shown in degrees, a full turn wrapping round; stored in radians.
            let turn = o["yaw"]
                .as_f64()
                .unwrap_or(0.0)
                .to_degrees()
                .rem_euclid(360.0);
            if let Some(v) = number(ui, "Turn", turn, None, 1.0, 1, "°") {
                let yaw = v.rem_euclid(360.0).to_radians();
                edits.push(object_set(session, "Turn scenery", index, "yaw", yaw));
            }
            let scale = o["scale"].as_f64().unwrap_or(1.0);
            if let Some(v) = number(ui, "Scale", scale, Some(OBJECT_SCALE), 0.01, 2, "") {
                edits.push(object_set(session, "Scale scenery", index, "scale", v));
            }
            // Over the ground where it stands (or, at an absolute height, that height);
            // Alt with Up and Down in the view does the same.
            let height = o["elevation"].as_f64().unwrap_or(0.0);
            if let Some(v) = number(ui, "Height", height, None, 0.02, 2, " m") {
                edits.push(object_set(session, "Raise scenery", index, "elevation", v));
            }
        }
    }
}

/// The scales the panel gives a scenery object (a map allows above 0 to 100).
const OBJECT_SCALE: std::ops::RangeInclusive<f64> = 0.05..=100.0;

/// A number of the selection, dragged or typed (taken on Enter or on leaving the field):
/// the new value, to `decimals`, when it changed. A value outside `range` stays until it
/// is edited.
fn number(
    ui: &mut Ui,
    name: &str,
    value: f64,
    range: Option<std::ops::RangeInclusive<f64>>,
    speed: f64,
    decimals: usize,
    suffix: &str,
) -> Option<f64> {
    let mut v = value;
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).size(11.5).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut field = egui::DragValue::new(&mut v)
                .speed(speed)
                .max_decimals(decimals)
                .suffix(suffix)
                .update_while_editing(false)
                .clamp_existing_to_range(false);
            if let Some(range) = range {
                field = field.range(range);
            }
            let response = ui.add(field);
            response.widget_info(|| {
                let mut info = egui::WidgetInfo::drag_value(true, v);
                info.label = Some(name.to_string());
                info
            });
        });
    });
    // As the field shows it, so entering and leaving the field changes nothing.
    let shown = |n: f64| {
        let unit = 10f64.powi(decimals as i32);
        (n * unit).round() / unit
    };
    (shown(v) != shown(value)).then(|| shown(v))
}

/// Field `field` of scenery.json's object `index`, as one undo step (a drag merges into
/// one).
fn object_set(session: &Session, label: &str, index: usize, field: &str, value: f64) -> Edit {
    let document = session.path("scenery.json");
    let pointer = format!("/objects/{index}/{field}");
    let merge = format!("{document}{pointer}");
    let mut edit = step(
        session,
        label,
        vec![Command::Set {
            document,
            pointer,
            value: json!(value),
            at: None,
        }],
    );
    edit.merge = Some(merge);
    edit
}

/// The selection's title with its icon.
fn header(
    ui: &mut Ui,
    session: &mut Session,
    _content: &canopy_content::Content,
    icon: Option<String>,
    title: &str,
) {
    ui.horizontal(|ui| {
        if let Some(texture) = icon
            .as_deref()
            .and_then(|i| session.blocks.palette.icon(ui.ctx(), i))
        {
            ui.add(egui::Image::from_texture((texture, vec2(40.0, 40.0))).corner_radius(6));
        }
        ui.label(RichText::new(title).size(15.0).color(TEXT).strong());
    });
}
