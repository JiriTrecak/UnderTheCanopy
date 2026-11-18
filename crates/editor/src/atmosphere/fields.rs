//! The atmosphere workbench's sections: every field of an atmosphere (D182) by what it
//! does, with its range; a derived atmosphere shows what it inherits and resets a field to
//! it.

use super::workbench::{Session, set_commands};
use crate::document::{Command, Context};
use crate::library::Kind;
use crate::tabs::Edit;
use crate::theme::*;
use egui::{RichText, Ui};
use serde_json::{Value, json};

/// How a field is edited.
#[derive(Clone, Copy)]
enum Field {
    /// A number in a range, with a step.
    Number(f64, f64, f64),
    /// A number over decades: a logarithmic slider in a range.
    Log(f64, f64),
    /// `#rrggbb`.
    Hex,
    /// A linear colour `[r, g, b]`, each 0 to this.
    Linear(f64),
    /// One of these words.
    Choice(&'static [&'static str]),
    /// Texels across a shadow map: a power of two, 512 to 4096.
    Resolution,
    /// The compass bearing of `light.sunDirection`, degrees.
    Bearing,
    /// The height above the horizon of `light.sunDirection`, degrees.
    Height,
}

use Field::*;

/// The object that switches a section on and off, and the value it starts from.
type Toggle = (&'static str, fn() -> Value);

/// A section: its title, an optional object that switches it on and off (with the value
/// it starts from), a pointer it shows only with, what holds while it is off, and its
/// fields (pointer, label, kind, tip).
struct Section {
    title: &'static str,
    toggle: Option<Toggle>,
    requires: Option<&'static str>,
    off: &'static str,
    fields: &'static [(&'static str, &'static str, Field, &'static str)],
}

const SECTION: Section = Section {
    title: "",
    toggle: None,
    requires: None,
    off: "",
    fields: &[],
};

fn cascades_default() -> Value {
    json!({"resolution": 2048, "exponent": 3.0, "transition": 0.1})
}
fn occlusion_default() -> Value {
    json!({"intensity": 0.6, "radius": 90.0, "power": 4.0, "bias": 3.0, "fadeDistance": 20000.0,
        "fadeRadius": 0.0, "mipBlend": 0.6, "mipScale": 1.7, "mipThreshold": 0.01, "quality": 60.0})
}
fn fog_of_war_default() -> Value {
    json!({"color": [0.05, 0.05, 0.06], "ring": 0.09, "noiseTile": 10.0,
        "strengthMultiplier": 1.0, "strengthSum": 0.0})
}
fn finish_default() -> Value {
    json!({"sharpenIntensity": 3.0, "sharpenClamp": 1.0, "sharpenRelaxation": 0.06,
        "sharpenDepthThreshold": 0.2})
}
fn bloom_default() -> Value {
    json!({"strength": 0.6, "threshold": 0.6, "knee": 0.2, "radius": 1.5})
}
fn distance_default() -> Value {
    json!({"style": "linear", "from": "eye", "color": "#3c463c", "start": 0, "end": 200, "max": 0.9})
}
fn height_default() -> Value {
    json!({"color": "#3c463c", "top": 0, "falloff": 6, "density": 0.05, "max": 0.8})
}

const SECTIONS: &[Section] = &[
    Section {
        title: "Sun",
        fields: &[
            (
                "/light/sunDirection",
                "Bearing",
                Bearing,
                "Compass degrees it shines from: 0 north, 90 east",
            ),
            (
                "/light/sunDirection",
                "Height",
                Height,
                "Degrees above the horizon",
            ),
            ("/light/sunColor", "Colour", Linear(64.0), "Linear"),
            (
                "/light/sunIntensity",
                "Intensity",
                Log(0.0, 200_000.0),
                "Lux",
            ),
        ],
        ..SECTION
    },
    Section {
        title: "Sky",
        fields: &[
            (
                "/light/skyColor",
                "Colour",
                Linear(64.0),
                "Linear, as an upward face sees it",
            ),
            (
                "/light/lowerColor",
                "Lower",
                Linear(64.0),
                "The lower hemisphere's, linear",
            ),
            ("/light/skyIntensity", "Intensity", Log(0.0, 100_000.0), ""),
            (
                "/light/reflectionAverage",
                "Reflections",
                Log(0.0, 1000.0),
                "Reflections scale with a surface's indirect light over this (unset: as they are)",
            ),
        ],
        ..SECTION
    },
    Section {
        title: "Camera",
        fields: &[
            (
                "/light/exposure",
                "Exposure",
                Log(1e-6, 1000.0),
                "Light times this before the tone curve",
            ),
            ("/light/vignette", "Vignette", Number(0.0, 1.0, 0.01), ""),
        ],
        ..SECTION
    },
    Section {
        title: "Shadows",
        fields: &[
            (
                "/light/dynamicShadowDistance",
                "Distance",
                Number(10.0, 2000.0, 1.0),
                "Metres of live shadows (140 when unset)",
            ),
            (
                "/light/shadowCeiling",
                "Giants' ceiling",
                Number(5.0, 500.0, 0.5),
                "Metres over a giant's base above which it casts no shadow (30 when unset)",
            ),
        ],
        ..SECTION
    },
    Section {
        title: "Shadow cascades",
        toggle: Some(("/light/shadowCascades", cascades_default)),
        off: "2048 texels, exponent 3, transition 0.1",
        fields: &[
            (
                "/light/shadowCascades/resolution",
                "Resolution",
                Resolution,
                "Texels across each cascade",
            ),
            (
                "/light/shadowCascades/exponent",
                "Split",
                Number(1.0, 8.0, 0.1),
                "Unreal's distribution exponent",
            ),
            (
                "/light/shadowCascades/transition",
                "Transition",
                Number(0.0, 0.5, 0.01),
                "Share of the near cascade blended into the far",
            ),
        ],
        ..SECTION
    },
    Section {
        title: "Ambient occlusion",
        toggle: Some(("/light/ambientOcclusion", occlusion_default)),
        fields: &[
            (
                "/light/ambientOcclusion/intensity",
                "Intensity",
                Number(0.0, 1.0, 0.01),
                "",
            ),
            (
                "/light/ambientOcclusion/radius",
                "Radius",
                Number(0.1, 500.0, 0.5),
                "",
            ),
            (
                "/light/ambientOcclusion/power",
                "Power",
                Number(0.1, 8.0, 0.05),
                "",
            ),
            (
                "/light/ambientOcclusion/bias",
                "Bias",
                Number(0.0, 10.0, 0.05),
                "",
            ),
            (
                "/light/ambientOcclusion/fadeDistance",
                "Fade distance",
                Log(0.0, 100_000.0),
                "Centimetres",
            ),
            (
                "/light/ambientOcclusion/fadeRadius",
                "Fade radius",
                Log(0.0, 100_000.0),
                "Centimetres",
            ),
            (
                "/light/ambientOcclusion/mipBlend",
                "Mip blend",
                Number(0.0, 1.0, 0.01),
                "",
            ),
            (
                "/light/ambientOcclusion/mipScale",
                "Mip scale",
                Number(0.5, 4.0, 0.05),
                "",
            ),
            (
                "/light/ambientOcclusion/mipThreshold",
                "Mip threshold",
                Number(0.0, 0.1, 0.001),
                "",
            ),
            (
                "/light/ambientOcclusion/quality",
                "Quality",
                Number(0.0, 100.0, 1.0),
                "Above 70: three levels (100 when unset)",
            ),
        ],
        ..SECTION
    },
    Section {
        title: "Fog of war",
        toggle: Some(("/light/fogOfWar", fog_of_war_default)),
        off: "Unseen ground shows as seen",
        fields: &[
            ("/light/fogOfWar/color", "Colour", Linear(4.0), "Linear"),
            (
                "/light/fogOfWar/ring",
                "Edge rings",
                Number(0.0, 10.0, 0.01),
                "Metres between the 16 rings the edge blurs over",
            ),
            (
                "/light/fogOfWar/noiseTile",
                "Noise tile",
                Log(0.01, 1000.0),
                "Metres one repeat of the edge's noise covers",
            ),
            (
                "/light/fogOfWar/strengthMultiplier",
                "Strength ×",
                Number(0.0, 10.0, 0.01),
                "",
            ),
            (
                "/light/fogOfWar/strengthSum",
                "Strength +",
                Number(-1.0, 1.0, 0.01),
                "Above 0 lets the scene through everywhere",
            ),
        ],
        ..SECTION
    },
    Section {
        title: "Finish",
        toggle: Some(("/light/finish", finish_default)),
        off: "The tone curve's picture as it is",
        fields: &[
            (
                "/light/finish/sharpenIntensity",
                "Sharpen",
                Number(0.0, 10.0, 0.01),
                "",
            ),
            (
                "/light/finish/sharpenClamp",
                "Clamp",
                Number(0.0, 1.0, 0.01),
                "",
            ),
            (
                "/light/finish/sharpenRelaxation",
                "Relaxation",
                Number(0.0, 1.0, 0.01),
                "",
            ),
            (
                "/light/finish/sharpenDepthThreshold",
                "Depth threshold",
                Number(0.0, 1000.0, 0.1),
                "Centimetres between neighbours",
            ),
        ],
        ..SECTION
    },
    Section {
        title: "Grade table",
        requires: Some("/light/lut"),
        fields: &[(
            "/light/lut/intensity",
            "Intensity",
            Number(0.0, 1.0, 0.01),
            "Over the identity; the table is in the file",
        )],
        ..SECTION
    },
    Section {
        title: "Bloom",
        toggle: Some(("/bloom", bloom_default)),
        fields: &[
            ("/bloom/strength", "Strength", Number(0.0, 8.0, 0.01), ""),
            (
                "/bloom/threshold",
                "Threshold",
                Number(0.0, 8.0, 0.01),
                "Linear light",
            ),
            ("/bloom/knee", "Knee", Number(0.0, 2.0, 0.01), ""),
            ("/bloom/radius", "Radius", Number(0.0, 8.0, 0.01), ""),
        ],
        ..SECTION
    },
    Section {
        title: "Fog",
        toggle: Some(("/fog/distance", distance_default)),
        fields: &[
            ("/fog/distance/color", "Colour", Hex, ""),
            (
                "/fog/distance/style",
                "Style",
                Choice(&["linear", "exponential", "exponentialSquared"]),
                "Linear: start to end; exponential: thick near; squared: clear, then a wall",
            ),
            (
                "/fog/distance/from",
                "Counts from",
                Choice(&["focus", "eye"]),
                "Eye: zooming out fogs more",
            ),
            (
                "/fog/distance/start",
                "Start",
                Number(0.0, 2000.0, 1.0),
                "Metres",
            ),
            (
                "/fog/distance/end",
                "End",
                Number(0.0, 4000.0, 1.0),
                "Metres (linear)",
            ),
            (
                "/fog/distance/density",
                "Density",
                Number(0.0, 0.2, 0.0005),
                "Per metre (exponential)",
            ),
            (
                "/fog/distance/max",
                "Most",
                Number(0.0, 1.0, 0.01),
                "The farthest ground and sky",
            ),
            (
                "/fog/blend",
                "Mixes",
                Choice(&["display", "linear"]),
                "Display keeps dark places dark",
            ),
        ],
        ..SECTION
    },
    Section {
        title: "Low fog",
        toggle: Some(("/fog/height", height_default)),
        fields: &[
            ("/fog/height/color", "Colour", Hex, ""),
            (
                "/fog/height/top",
                "Top",
                Number(-30.0, 60.0, 0.5),
                "Metres; a cliff level is 3",
            ),
            (
                "/fog/height/falloff",
                "Falloff",
                Number(0.1, 100.0, 0.1),
                "Metres to a third",
            ),
            (
                "/fog/height/density",
                "Density",
                Number(0.0, 1.0, 0.001),
                "",
            ),
            ("/fog/height/max", "Most", Number(0.0, 1.0, 0.01), ""),
        ],
        ..SECTION
    },
    Section {
        title: "Weather",
        fields: &[(
            "/weather",
            "Default weather",
            Choice(&["clear", "rain", "snow", "spores", "enchantedForest"]),
            "Maps that set none have it",
        )],
        ..SECTION
    },
];

/// Whether `pointer` holds a linear colour (else a `#rrggbb` one): what a picked colour
/// is written as.
pub fn is_linear(pointer: &str) -> bool {
    SECTIONS
        .iter()
        .flat_map(|s| s.fields)
        .any(|(p, _, kind, _)| *p == pointer && matches!(kind, Linear(_)))
}

fn edit(document: &str, label: &str, pointer: &str, commands: Vec<Command>) -> Edit {
    Edit {
        label: label.into(),
        context: Context {
            editor: Kind::Atmospheres,
            document: document.into(),
            pointer: Some(pointer.into()),
        },
        commands,
        merge: Some(format!("{document}{pointer}")),
    }
}

/// A slider moving by `step`. egui's default clamping snaps the shown value to the step
/// every frame and reports that as a change, so a stored value off the step (a sun angle
/// read back from its vector, a little float noise) would write itself again each frame:
/// an edit nobody made, which undo never gets past. The callers clamp what they write.
fn stepped(v: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64) -> egui::Slider<'_> {
    egui::Slider::new(v, range)
        .step_by(step)
        .clamping(egui::SliderClamping::Never)
}

fn round_to(v: f64, step: f64) -> f64 {
    let rounded = (v / step).round() * step;
    // Clean decimals: as many as the step has.
    let decimals = (-step.log10().floor()).max(0.0) as i32;
    let k = 10f64.powi(decimals);
    (rounded * k).round() / k
}

/// `v` to four significant digits.
fn significant(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let k = 10f64.powi(3 - v.abs().log10().floor() as i32);
    (v * k).round() / k
}

fn triple(value: Option<&Value>) -> Option<[f64; 3]> {
    let a = value?.as_array()?;
    Some([0, 1, 2].map(|i| a.get(i).and_then(Value::as_f64).unwrap_or(0.0)))
}

/// Every section. `raw` is the file as written, `resolved` with its bases under it.
pub fn sections(
    ui: &mut Ui,
    session: &mut Session,
    raw: &Value,
    resolved: &Value,
    document: &str,
    edits: &mut Vec<Edit>,
) {
    let derived = raw.get("base").is_some();
    let in_base = |pointer: &str| {
        derived && raw.pointer(pointer).is_none() && resolved.pointer(pointer).is_some()
    };
    for section in SECTIONS {
        if section
            .requires
            .is_some_and(|p| resolved.pointer(p).is_none_or(Value::is_null))
        {
            continue;
        }
        let on = section
            .toggle
            .is_none_or(|(p, _)| resolved.pointer(p).is_some_and(|v| !v.is_null()));
        let open = session.open.contains(&section.title);
        let header = ui.horizontal(|ui| {
            let arrow = if open { "▾" } else { "▸" };
            let response = ui.add(
                egui::Label::new(
                    RichText::new(format!("{arrow} {}", section.title))
                        .color(TEXT)
                        .size(13.0),
                )
                .sense(egui::Sense::click()),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, section.title)
            });
            if let Some((pointer, default)) = section.toggle {
                let mut value = on;
                let response = ui.checkbox(&mut value, "").on_hover_text(if on {
                    "Turn it off"
                } else {
                    "Turn it on"
                });
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Checkbox,
                        true,
                        on,
                        format!("{} on", section.title),
                    )
                });
                if response.changed() {
                    let commands = if value {
                        set_commands(document, raw, pointer, default())
                    } else if derived
                        && resolved.pointer(pointer).is_some()
                        && raw.pointer(pointer).is_none()
                    {
                        // Inherited: switched off over the base.
                        set_commands(document, raw, pointer, Value::Null)
                    } else {
                        vec![Command::Remove {
                            document: document.into(),
                            pointer: pointer.into(),
                        }]
                    };
                    edits.push(edit(document, section.title, pointer, commands));
                }
            }
            response.clicked()
        });
        if header.inner {
            if open {
                session.open.retain(|t| *t != section.title);
            } else {
                session.open.push(section.title);
            }
        }
        if !open {
            continue;
        }
        if !on {
            if !section.off.is_empty() {
                ui.label(RichText::new(section.off).color(FAINT).size(11.5));
            }
            ui.add_space(6.0);
            continue;
        }
        egui::Grid::new(("atmosphere section", section.title))
            .num_columns(3)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                for (pointer, label, kind, tip) in section.fields {
                    field(
                        ui, session, raw, resolved, document, derived, &in_base, edits, pointer,
                        label, *kind, tip,
                    );
                }
            });
        ui.add_space(6.0);
    }
}

/// One row: its label, its widget and, on a derived atmosphere's own field, the reset.
#[allow(clippy::too_many_arguments)]
fn field(
    ui: &mut Ui,
    session: &mut Session,
    raw: &Value,
    resolved: &Value,
    document: &str,
    derived: bool,
    in_base: &dyn Fn(&str) -> bool,
    edits: &mut Vec<Edit>,
    pointer: &'static str,
    label: &'static str,
    kind: Field,
    tip: &str,
) {
    let inherited = in_base(pointer);
    let mut text = RichText::new(label)
        .size(12.0)
        .color(if inherited { FAINT } else { SOFT });
    if !inherited && derived && raw.pointer(pointer).is_some() {
        text = text.strong();
    }
    let response = ui.label(text);
    if !tip.is_empty() {
        response.on_hover_text(tip);
    }
    let value = resolved.pointer(pointer);
    let mut next: Option<Value> = None;
    // A slider named for its field, for screen readers and the editor's tests.
    let named = |r: &egui::Response, v: f64| {
        r.widget_info(|| egui::WidgetInfo::slider(true, v, label));
    };
    match kind {
        Number(min, max, step) => {
            let mut v = value
                .and_then(Value::as_f64)
                .unwrap_or_else(|| unset_value(pointer, min));
            let r = ui.add(stepped(&mut v, min..=max, step));
            named(&r, v);
            if r.changed() {
                next = Some(json!(round_to(v.clamp(min, max), step)));
            }
            if value.is_none() {
                r.on_hover_text("Not set");
            }
        }
        Log(min, max) => {
            let mut v = value
                .and_then(Value::as_f64)
                .unwrap_or_else(|| unset_value(pointer, min));
            let r = ui.add(
                egui::Slider::new(&mut v, min..=max)
                    .logarithmic(true)
                    .smallest_positive(1e-4)
                    .max_decimals(4),
            );
            named(&r, v);
            if r.changed() {
                next = Some(json!(significant(v)));
            }
            if value.is_none() {
                r.on_hover_text("Not set");
            }
        }
        Bearing | Height => {
            let towards = triple(value).unwrap_or([0.0, 1.0, 0.0]);
            let (bearing, height) = super::sun_angles(towards);
            let r = if matches!(kind, Bearing) {
                let mut v = bearing;
                let r = ui.add(stepped(&mut v, 0.0..=359.9, 0.5).suffix("°"));
                if r.changed() {
                    next = Some(json!(super::sun_vector(v.clamp(0.0, 359.9), height)));
                }
                (r, v)
            } else {
                let mut v = height;
                let r = ui.add(stepped(&mut v, 1.0..=90.0, 0.5).suffix("°"));
                if r.changed() {
                    next = Some(json!(super::sun_vector(bearing, v.clamp(1.0, 90.0))));
                }
                (r, v)
            };
            named(&r.0, r.1);
        }
        Resolution => {
            let current = value.and_then(Value::as_u64).unwrap_or(2048);
            egui::ComboBox::from_id_salt(("atmosphere choice", pointer))
                .selected_text(current.to_string())
                .show_ui(ui, |ui| {
                    for n in [512u64, 1024, 2048, 4096] {
                        if ui.selectable_label(current == n, n.to_string()).clicked()
                            && n != current
                        {
                            next = Some(json!(n));
                        }
                    }
                });
        }
        Hex => {
            let text = value.and_then(Value::as_str).unwrap_or("#ffffff");
            let mut rgb = parse(text).unwrap_or([255, 255, 255]);
            ui.horizontal(|ui| {
                let r = egui::widgets::color_picker::color_edit_button_srgb(ui, &mut rgb);
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, label)
                });
                if r.changed() {
                    next = Some(json!(format!(
                        "#{:02x}{:02x}{:02x}",
                        rgb[0], rgb[1], rgb[2]
                    )));
                }
                pick_button(ui, session, pointer);
            });
        }
        Linear(most) => {
            let mut c = triple(value).unwrap_or([1.0, 1.0, 1.0]);
            ui.horizontal(|ui| {
                // The picker shows the colour at most 1 bright; its brightness above
                // stays as it is.
                let scale = c.iter().copied().fold(1.0, f64::max);
                let mut shown = c.map(|v| (v / scale) as f32);
                let r = egui::widgets::color_picker::color_edit_button_rgb(ui, &mut shown);
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, label)
                });
                if r.changed() {
                    next = Some(json!(shown.map(|v| significant(f64::from(v) * scale))));
                }
                let mut typed = false;
                for v in &mut c {
                    typed |= ui
                        .add(
                            egui::DragValue::new(v)
                                .range(0.0..=most)
                                .speed(0.002)
                                .max_decimals(4),
                        )
                        .changed();
                }
                if typed {
                    next = Some(json!(c.map(significant)));
                }
                pick_button(ui, session, pointer);
            });
        }
        Choice(options) => {
            let current = value.and_then(Value::as_str).unwrap_or(options[0]);
            let mut chosen = None;
            egui::ComboBox::from_id_salt(("atmosphere choice", pointer))
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for o in options {
                        if ui.selectable_label(current == *o, *o).clicked() {
                            chosen = Some(*o);
                        }
                    }
                });
            if let Some(o) = chosen.filter(|o| *o != current) {
                next = Some(json!(o));
            }
        }
    }
    // A derived atmosphere's own field goes back to the base's.
    if derived && raw.pointer(pointer).is_some() {
        if ui
            .small_button("↺")
            .on_hover_text("Back to the base's")
            .clicked()
        {
            edits.push(edit(
                document,
                label,
                pointer,
                vec![Command::Remove {
                    document: document.into(),
                    pointer: pointer.into(),
                }],
            ));
        }
    } else {
        ui.label("");
    }
    ui.end_row();
    if let Some(v) = next {
        edits.push(edit(
            document,
            label,
            pointer,
            set_commands(document, raw, pointer, v),
        ));
    }
}

/// The eyedropper for a colour field: the next click on a picture fills it.
fn pick_button(ui: &mut Ui, session: &mut Session, pointer: &'static str) {
    let picking = session.picking == Some(pointer);
    if ui
        .selectable_label(picking, "Pick")
        .on_hover_text("Take the colour from a picture")
        .clicked()
    {
        session.picking = if picking { None } else { Some(pointer) };
    }
}

fn parse(text: &str) -> Option<[u8; 3]> {
    let h = text.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// What an optional number is when unset, as the renderer reads it.
fn unset_value(pointer: &str, min: f64) -> f64 {
    use canopy_render::environment::{DEFAULT_SHADOW_CEILING, DEFAULT_SHADOW_DISTANCE};
    match pointer {
        "/fog/distance/max" | "/fog/height/max" | "/light/reflectionAverage" => 1.0,
        "/light/dynamicShadowDistance" => f64::from(DEFAULT_SHADOW_DISTANCE),
        "/light/shadowCeiling" => f64::from(DEFAULT_SHADOW_CEILING),
        "/light/ambientOcclusion/quality" => 100.0,
        _ => min,
    }
}
