//! The atmosphere workbench's sections: every field of an atmosphere by what it does,
//! with its range; a derived atmosphere shows what it inherits and resets a field to it.

use super::workbench::{Session, Slot, set_commands};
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
    /// `#rrggbb`.
    Color,
    Bool,
    /// One of these words.
    Choice(&'static [&'static str]),
}

use Field::*;

/// The object that switches a section on and off, and the value it starts from.
type Toggle = (&'static str, fn() -> Value);

/// A section: its title, an optional object that switches it on and off (with the value
/// it starts from), and its fields (pointer, label, kind, tip).
struct Section {
    title: &'static str,
    toggle: Option<Toggle>,
    fields: &'static [(&'static str, &'static str, Field, &'static str)],
}

fn units_default() -> Value {
    json!({"keyTint": "#ffe2c4", "keyStrength": 0.6, "fillTint": "#8796b8", "fillStrength": 0.3})
}
fn distance_default() -> Value {
    json!({"style": "linear", "from": "eye", "color": "#3c463c", "start": 0, "end": 200, "max": 0.9})
}
fn height_default() -> Value {
    json!({"color": "#3c463c", "top": 0, "falloff": 6, "density": 0.05, "max": 0.8})
}

const SECTIONS: &[Section] = &[
    Section {
        title: "Light",
        toggle: None,
        fields: &[
            (
                "/light/sunTint",
                "Sun tint",
                Color,
                "Over the moods' sun colour",
            ),
            (
                "/light/sunStrength",
                "Sun strength",
                Number(0.0, 3.0, 0.01),
                "Over the moods' sun",
            ),
            (
                "/light/sunDirection",
                "Sun direction",
                Number(-180.0, 180.0, 1.0),
                "Degrees the sun's path turns about the vertical",
            ),
            (
                "/light/sunHeight",
                "Sun height",
                Number(15.0, 85.0, 0.5),
                "How high it climbs (60: as it is)",
            ),
            (
                "/light/ambientTint",
                "Ambient tint",
                Color,
                "Over the moods' ambient",
            ),
            (
                "/light/ambientStrength",
                "Ambient strength",
                Number(0.0, 3.0, 0.01),
                "Light from everywhere",
            ),
            (
                "/light/skyTint",
                "Sky tint",
                Color,
                "The sky's light from above",
            ),
            (
                "/light/fillStrength",
                "Sky fill",
                Number(0.0, 3.0, 0.01),
                "Light from the sky's half",
            ),
            (
                "/light/environmentStrength",
                "Reflections",
                Number(0.0, 4.0, 0.01),
                "The sky light and reflections surfaces take (1 when unset)",
            ),
            (
                "/light/shadowSoftness",
                "Shadow softness",
                Number(0.0, 8.0, 0.1),
                "Shadow edge in texels",
            ),
            (
                "/light/shadowSpread",
                "Shadow spread",
                Number(0.0, 12.0, 0.1),
                "The sun's width in degrees: shadows widen away from their caster (0: one width)",
            ),
            (
                "/light/canyonShade",
                "Canyon shade",
                Number(0.0, 32.0, 0.1),
                "Darkens ambient light where terrain hides the sky (0: none)",
            ),
            (
                "/light/canyonShadeTint",
                "Canyon tint",
                Color,
                "What ambient light keeps deep in a canyon",
            ),
            (
                "/light/frost",
                "Frost",
                Number(0.0, 1.0, 0.01),
                "Rime on the scenery",
            ),
        ],
    },
    Section {
        title: "Unit light",
        toggle: Some(("/light/units", units_default)),
        fields: &[
            (
                "/light/units/keyTint",
                "Key tint",
                Color,
                "Over the moods' sun",
            ),
            (
                "/light/units/keyStrength",
                "Key strength",
                Number(0.0, 6.0, 0.01),
                "",
            ),
            (
                "/light/units/keyDirection",
                "Key direction",
                Number(-180.0, 180.0, 1.0),
                "The sun's when unset",
            ),
            (
                "/light/units/keyHeight",
                "Key height",
                Number(15.0, 85.0, 0.5),
                "The sun's when unset",
            ),
            (
                "/light/units/fillTint",
                "Fill tint",
                Color,
                "Over the moods' ambient",
            ),
            (
                "/light/units/fillStrength",
                "Fill strength",
                Number(0.0, 6.0, 0.01),
                "",
            ),
            (
                "/light/units/followsDaylight",
                "Follows the sun",
                Bool,
                "Off: holds noon's light all day",
            ),
        ],
    },
    Section {
        title: "Fog",
        toggle: Some(("/fog/distance", distance_default)),
        fields: &[
            (
                "/fog/distance/color",
                "Colour",
                Color,
                "By day; the hour darkens it when it follows the ambient",
            ),
            (
                "/fog/distance/style",
                "Style",
                Choice(&["linear", "exponential", "exponentialSquared"]),
                "Linear: start to end; exponential: thick near; squared: clear, then a wall",
            ),
            (
                "/fog/distance/from",
                "Counts from",
                Choice(&["eye", "focus"]),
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
                "/fog/followsDaylight",
                "Follows the ambient",
                Bool,
                "Off: the fog glows by itself",
            ),
            (
                "/fog/blend",
                "Mixes",
                Choice(&["display", "linear"]),
                "Display keeps dark places dark",
            ),
        ],
    },
    Section {
        title: "Low fog",
        toggle: Some(("/fog/height", height_default)),
        fields: &[
            ("/fog/height/color", "Colour", Color, ""),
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
    },
    Section {
        title: "Haze",
        toggle: None,
        fields: &[
            ("/haze/color", "Colour", Color, "Beyond the map"),
            ("/haze/start", "Start", Number(0.0, 4000.0, 1.0), "Metres"),
            ("/haze/end", "End", Number(1.0, 8000.0, 1.0), "Metres"),
        ],
    },
    Section {
        title: "Grade",
        toggle: None,
        fields: &[
            ("/grade/exposure", "Exposure", Number(0.25, 4.0, 0.01), ""),
            ("/grade/contrast", "Contrast", Number(0.5, 2.0, 0.01), ""),
            (
                "/grade/saturation",
                "Saturation",
                Number(0.0, 2.0, 0.01),
                "",
            ),
            (
                "/grade/highlightShoulder",
                "Highlight shoulder",
                Number(0.0, 0.99, 0.01),
                "0 clips",
            ),
            ("/grade/vignette", "Vignette", Number(0.0, 1.0, 0.01), ""),
            ("/grade/curve", "Filmic curve", Number(0.0, 1.0, 0.01), ""),
            ("/grade/clarity", "Clarity", Number(0.0, 1.0, 0.01), ""),
        ],
    },
    Section {
        title: "Canopy shade",
        toggle: None,
        fields: &[
            (
                "/canopy/strength",
                "Strength",
                Number(0.0, 1.0, 0.01),
                "0: no crowns overhead",
            ),
            ("/canopy/coverage", "Coverage", Number(0.1, 0.95, 0.01), ""),
            ("/canopy/scale", "Scale", Number(16.0, 1024.0, 1.0), ""),
            ("/canopy/softness", "Softness", Number(0.01, 0.45, 0.01), ""),
            ("/canopy/skyShade", "Sky shade", Number(0.0, 1.0, 0.01), ""),
            ("/canopy/sway", "Sway", Number(0.0, 3.0, 0.01), ""),
        ],
    },
    Section {
        title: "Light shafts",
        toggle: None,
        fields: &[
            ("/shafts/enabled", "On", Bool, ""),
            ("/shafts/color", "Haze colour", Color, ""),
            ("/shafts/density", "Haze", Number(0.0, 0.08, 0.0001), ""),
            (
                "/shafts/shaftDensity",
                "Shafts",
                Number(0.0, 0.01, 0.0001),
                "",
            ),
            (
                "/shafts/sunStrength",
                "Shaft light",
                Number(0.0, 3.0, 0.01),
                "",
            ),
            (
                "/shafts/baseHeight",
                "Base height",
                Number(-32.0, 64.0, 0.1),
                "",
            ),
            (
                "/shafts/heightFalloff",
                "Height falloff",
                Number(0.5, 24.0, 0.1),
                "",
            ),
            (
                "/shafts/shaftElevation",
                "Shaft angle",
                Number(10.0, 90.0, 1.0),
                "",
            ),
        ],
    },
    Section {
        title: "Contact shade",
        toggle: None,
        fields: &[
            ("/contact/strength", "Strength", Number(0.0, 1.0, 0.01), ""),
            ("/contact/radius", "Radius", Number(0.1, 8.0, 0.05), ""),
        ],
    },
    Section {
        title: "Weather",
        toggle: None,
        fields: &[(
            "/weather",
            "Default weather",
            Choice(&[
                "clear",
                "rain",
                "snow",
                "godRays",
                "enchantedForest",
                "spores",
            ]),
            "Maps that set none have it",
        )],
    },
];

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
        let on = section
            .toggle
            .is_none_or(|(p, _)| resolved.pointer(p).is_some_and(|v| !v.is_null()));
        let open = session.open.contains(&section.title);
        let header = ui.horizontal(|ui| {
            let arrow = if open { "▾" } else { "▸" };
            let clicked = ui
                .add(
                    egui::Label::new(
                        RichText::new(format!("{arrow} {}", section.title))
                            .color(TEXT)
                            .size(13.0),
                    )
                    .sense(egui::Sense::click()),
                )
                .clicked();
            if let Some((pointer, default)) = section.toggle {
                let mut value = on;
                if ui
                    .checkbox(&mut value, "")
                    .on_hover_text(if on { "Turn it off" } else { "Turn it on" })
                    .changed()
                {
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
            clicked
        });
        if header.inner {
            if open {
                session.open.retain(|t| *t != section.title);
            } else {
                session.open.push(section.title);
            }
        }
        if !open || !on {
            continue;
        }
        egui::Grid::new(("atmosphere section", section.title))
            .num_columns(3)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                for (pointer, label, kind, tip) in section.fields {
                    let inherited = in_base(pointer);
                    let mut text = RichText::new(*label).size(12.0).color(if inherited {
                        FAINT
                    } else {
                        SOFT
                    });
                    if !inherited && derived && raw.pointer(pointer).is_some() {
                        text = text.strong();
                    }
                    let response = ui.label(text);
                    if !tip.is_empty() {
                        response.on_hover_text(*tip);
                    }
                    let value = resolved.pointer(pointer);
                    let mut next: Option<Value> = None;
                    match kind {
                        Number(min, max, step) => {
                            let mut v = value
                                .and_then(Value::as_f64)
                                .unwrap_or_else(|| unset_value(pointer, *min));
                            let unset = value.is_none();
                            let slider = egui::Slider::new(&mut v, *min..=*max).step_by(*step);
                            let r = ui.add(slider);
                            if r.changed() {
                                next = Some(json!((v / step).round() * step));
                            }
                            if unset {
                                r.on_hover_text("Not set");
                            }
                        }
                        Color => {
                            let text = value.and_then(Value::as_str).unwrap_or("#ffffff");
                            let mut rgb = parse(text).unwrap_or([255, 255, 255]);
                            ui.horizontal(|ui| {
                                if egui::widgets::color_picker::color_edit_button_srgb(ui, &mut rgb)
                                    .changed()
                                {
                                    next = Some(json!(format!(
                                        "#{:02x}{:02x}{:02x}",
                                        rgb[0], rgb[1], rgb[2]
                                    )));
                                }
                                let picking = session.picking == Some(Slot::Field(pointer));
                                if ui
                                    .selectable_label(picking, "Pick")
                                    .on_hover_text("Take the colour from a picture")
                                    .clicked()
                                {
                                    session.picking = if picking {
                                        None
                                    } else {
                                        Some(Slot::Field(pointer))
                                    };
                                }
                            });
                        }
                        Bool => {
                            let mut v = value.and_then(Value::as_bool).unwrap_or(true);
                            if ui.checkbox(&mut v, "").changed() {
                                next = Some(json!(v));
                            }
                        }
                        Choice(options) => {
                            let current = value.and_then(Value::as_str).unwrap_or(options[0]);
                            let mut chosen = None;
                            egui::ComboBox::from_id_salt(("atmosphere choice", *pointer))
                                .selected_text(current)
                                .show_ui(ui, |ui| {
                                    for o in *options {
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
                                    pointer: (*pointer).into(),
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
            });
        ui.add_space(6.0);
    }
}

fn parse(text: &str) -> Option<[u8; 3]> {
    let h = text.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// What an optional number is when unset, as the renderer reads it.
fn unset_value(pointer: &str, min: f64) -> f64 {
    match pointer {
        "/light/environmentStrength"
        | "/canopy/skyShade"
        | "/fog/distance/max"
        | "/fog/height/max" => 1.0,
        "/light/shadowCeiling" => 75.0,
        _ => min,
    }
}
