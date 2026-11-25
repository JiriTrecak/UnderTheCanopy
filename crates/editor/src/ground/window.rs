//! The Ground textures window (D172): over the map view, which stays live under it. Each
//! of the biome's layers with its picture, its scale in metres a tile, its tint and its
//! blend settings; Replace (another of the package's ground textures, or one from disk);
//! the outside texture's marker, Keep as asset… and Remove; the view helpers.

use super::{Keep, KeepRequest, Lab, biome_document, layers, metres_per_tile, tiling_for};
use crate::document::{Command, Context};
use crate::library::Kind;
use crate::map::Session;
use crate::tabs::Edit;
use crate::theme::*;
use egui::{Color32, Frame, Id, Margin, RichText, Stroke, Ui, vec2};
use serde_json::{Value, json};

/// The scales the slider spans, metres a tile (typed values may go beyond, to what the
/// biome's check allows: tiling 0.001–16).
const SCALES: std::ops::RangeInclusive<f64> = 1.0..=400.0;
const TYPED: std::ops::RangeInclusive<f64> = 0.79..=12_500.0;

/// What the window works on.
pub struct Input<'a> {
    pub lab: &'a mut Lab,
    /// The map's biome, and its document as the store holds it.
    pub biome: &'a str,
    pub document: Option<&'a Value>,
    pub content: Option<&'a canopy_content::Content>,
}

/// An edit of the biome document, kept in the map's undo context; `merge` folds a drag
/// into one step.
fn edit(session: &Session, label: &str, commands: Vec<Command>, merge: Option<String>) -> Edit {
    Edit {
        label: label.to_string(),
        context: Context {
            editor: Kind::Maps,
            document: session.path("map.json"),
            pointer: None,
        },
        commands,
        merge,
    }
}

fn set(document: &str, pointer: String, value: Value) -> Command {
    Command::Set {
        document: document.to_string(),
        pointer,
        value,
        at: None,
    }
}

/// A short name for a ground texture asset.
fn short(asset: &str) -> String {
    let name = asset.trim_start_matches("asset.terrain.").replace('-', " ");
    let mut chars = name.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Draws the window while it is open; returns its edits.
pub fn window(ctx: &egui::Context, session: &mut Session, input: Input<'_>) -> Vec<Edit> {
    let Input {
        lab,
        biome,
        document: biome_doc,
        content,
    } = input;
    lab.poll(ctx);
    let mut edits = Vec::new();
    if !lab.open {
        return edits;
    }
    let path = biome_document(biome);
    egui::Window::new("Ground textures")
        .id(Id::new("ground-textures"))
        .collapsible(false)
        .resizable(false)
        .default_pos(ctx.content_rect().left_top() + vec2(330.0, 170.0))
        // Below the header and the view switch, whatever its height.
        .constrain_to({
            let r = ctx.content_rect();
            egui::Rect::from_min_max(r.min + vec2(0.0, 166.0), r.max - vec2(0.0, 28.0))
        })
        .frame(
            Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(10)
                .inner_margin(Margin::same(14)),
        )
        .show(ctx, |ui| {
            ui.set_width(400.0);
            contents(
                ui, session, lab, biome, &path, biome_doc, content, &mut edits,
            );
        });
    edits
}

#[allow(clippy::too_many_arguments)]
fn contents(
    ui: &mut Ui,
    session: &mut Session,
    lab: &mut Lab,
    biome: &str,
    path: &str,
    document: Option<&Value>,
    content: Option<&canopy_content::Content>,
    edits: &mut Vec<Edit>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(biome).size(12.0).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Close").clicked() {
                lab.open = false;
            }
        });
    });
    // The view helpers: the same two distances every time, so scales compare.
    ui.horizontal(|ui| {
        use canopy_render::camera::{
            GAME_PITCH_DEGREES, NEAREST_DISTANCE, game_distance, game_fov_degrees,
        };
        let mut frame = |distance: f32| {
            let camera = &mut session.camera;
            camera.distance = distance;
            camera.pitch = GAME_PITCH_DEGREES.to_radians();
            camera.yaw = 0.0;
            camera.lens = Some(game_fov_degrees());
            session.blocks.looking = None;
        };
        if ui
            .button("Game view")
            .on_hover_text("The game's camera at its normal zoom")
            .clicked()
        {
            frame(game_distance());
        }
        if ui
            .button("Close-up")
            .on_hover_text("The game's camera at the nearest a player zooms")
            .clicked()
        {
            frame(NEAREST_DISTANCE);
        }
    });
    ui.label(
        RichText::new("Scale: metres of ground one tile of the texture covers.")
            .size(11.0)
            .color(FAINT),
    );
    // Keep's confirmation stands above the layers, where it is seen.
    keep_section(ui, lab);
    let Some(document) = document else {
        ui.label(RichText::new("The biome's document is not in this package.").color(MUTED));
        return;
    };
    let list = layers(document);
    if list.is_empty() {
        ui.label(RichText::new("This biome takes its ground from another.").color(MUTED));
        return;
    }
    let pack = session.blocks.caches.palette.pack().cloned();
    let library = content.map(super::library).unwrap_or_default();
    // The window stands below the header (`window`'s constraint): the rest of it is
    // its header rows and the outside texture's section (Keep's above them when open).
    let below = if lab.keep.is_some() { 700.0 } else { 540.0 };
    let height = (ui.ctx().content_rect().height() - below).clamp(160.0, 640.0);
    egui::ScrollArea::vertical()
        .max_height(height)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (i, layer) in list.iter().enumerate() {
                ui.add_space(6.0);
                Frame::new()
                    .fill(RAISED)
                    .corner_radius(6)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        row(ui, session, lab, path, i, layer, &library, edits);
                    });
            }
        });
    ui.add_space(10.0);
    outside_section(ui, lab, path, &list, pack.as_deref());
}

/// One layer: its picture and names, its numbers, its actions.
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut Ui,
    session: &mut Session,
    lab: &mut Lab,
    path: &str,
    i: usize,
    layer: &super::Layer<'_>,
    library: &[(String, String, String)],
    edits: &mut Vec<Edit>,
) {
    let value = layer.value;
    let albedo = value["albedo"].as_str().unwrap_or_default().to_string();
    let preview = lab.preview(path, i);
    let outside = preview.map(|p| {
        let source: Vec<String> = p.source.iter().map(|s| s.display().to_string()).collect();
        (
            format!("{} · {}", p.name, p.summary),
            p.kept.clone(),
            p.thumb.as_ref().map(|t| t.id()),
            source.join("\n"),
        )
    });
    ui.horizontal(|ui| {
        let thumb = match &outside {
            Some((_, _, thumb, _)) => *thumb,
            None => session.blocks.caches.palette.ground(ui.ctx(), &albedo),
        };
        let size = vec2(52.0, 52.0);
        match thumb {
            Some(id) => {
                ui.add(egui::Image::new((id, size)).corner_radius(4));
            }
            None => {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter().rect_filled(rect, 4, SELECTED);
            }
        }
        ui.vertical(|ui| {
            ui.label(RichText::new(&layer.name).size(13.0).color(TEXT).strong());
            match &outside {
                Some((name, kept, _, source)) => {
                    ui.label(RichText::new(name).size(11.5).color(SOFT))
                        .on_hover_text(source.as_str());
                    let marker = match kept {
                        Some(id) => format!("Kept as {id}: cook to see it from the pack"),
                        None => "Outside texture: this session only, never saved".to_string(),
                    };
                    let response = ui.label(RichText::new(marker).size(11.0).color(DIRTY));
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Label,
                            true,
                            format!("{} shows an outside texture", layer.name),
                        )
                    });
                }
                None => {
                    ui.label(RichText::new(short(&albedo)).size(11.5).color(MUTED));
                }
            }
        });
    });
    let number = |key: &str, default: f64| value[key].as_f64().unwrap_or(default);
    let push = |edits: &mut Vec<Edit>, session: &Session, label: &str, key: &str, v: Value| {
        edits.push(edit(
            session,
            &format!("{} {label}", layer.name),
            vec![set(path, format!("{}/{key}", layer.pointer), v)],
            Some(format!("ground:{path}:{}:{key}", layer.pointer)),
        ));
    };
    // Scale.
    let tiling = number("tiling", 1.0);
    let mut metres = metres_per_tile(tiling);
    let response = ui.add(
        egui::Slider::new(&mut metres, SCALES)
            .logarithmic(true)
            .clamping(egui::SliderClamping::Never)
            .max_decimals(2)
            .suffix(" m")
            .text(format!("{} scale", layer.name)),
    );
    if response.changed() {
        let metres = metres.clamp(*TYPED.start(), *TYPED.end());
        let rounded = (tiling_for(metres) * 1e5).round() / 1e5;
        if (rounded - tiling).abs() > 1e-9 {
            push(edits, session, "scale", "tiling", json!(rounded));
        }
    }
    // Tint.
    let hex = value["tint"].as_str().unwrap_or("#ffffff");
    let parse = |h: &str| -> [u8; 3] {
        let h = h.trim_start_matches('#');
        let byte =
            |k: usize| u8::from_str_radix(h.get(k..k + 2).unwrap_or("ff"), 16).unwrap_or(255);
        [byte(0), byte(2), byte(4)]
    };
    let mut rgb = parse(hex);
    ui.horizontal(|ui| {
        let response = egui::widgets::color_picker::color_edit_button_srgb(ui, &mut rgb);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::ColorButton,
                true,
                format!("{} tint", layer.name),
            )
        });
        ui.label(RichText::new(format!("Tint {hex}")).size(11.5).color(MUTED));
    });
    if rgb != parse(hex) {
        let text = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
        push(edits, session, "tint", "tint", json!(text));
    }
    // How the texture lies on the ground: its turn and where its repeat starts.
    let rotation = number("rotation", 0.0);
    let mut turned = rotation;
    let response = ui
        .add(
            egui::Slider::new(&mut turned, -180.0..=180.0)
                .max_decimals(1)
                .suffix("°")
                .text(format!("{} rotation", layer.name)),
        )
        .on_hover_text("Turns the texture on the ground");
    if response.changed() && (turned - rotation).abs() > 1e-9 {
        push(
            edits,
            session,
            "rotation",
            "rotation",
            json!((turned * 10.0).round() / 10.0),
        );
    }
    let offset = [0, 1].map(|k| value["offset"][k].as_f64().unwrap_or(0.0));
    for (k, axis) in ["u", "v"].into_iter().enumerate() {
        let mut v = offset[k];
        let response = ui
            .add(
                egui::Slider::new(&mut v, 0.0..=1.0)
                    .max_decimals(3)
                    .text(format!("{} offset {axis}", layer.name)),
            )
            .on_hover_text("Moves the texture's repeat along its own axis");
        if response.changed() && (v - offset[k]).abs() > 1e-9 {
            let mut both = offset;
            both[k] = (v * 1000.0).round() / 1000.0;
            push(edits, session, "offset", "offset", json!(both));
        }
    }
    // The base (soil) is everywhere under the rest: it blends with nothing.
    if i > 0 {
        let fields: [(&str, &str, std::ops::RangeInclusive<f64>, f64, &str); 3] = [
            (
                "blend",
                "blend",
                -1.0..=1.0,
                0.0,
                "Height-blend sharpness; below 0 by weight alone",
            ),
            (
                "breakup",
                "breakup",
                0.0..=1.0,
                0.0,
                "How far the painted edge wanders",
            ),
            (
                "edge",
                "edge",
                0.0..=1.0,
                0.0,
                "Darkens the layer towards its fringe",
            ),
        ];
        for (key, label, range, default, hint) in fields {
            let old = number(key, default);
            let mut v = old;
            let response = ui
                .add(
                    egui::Slider::new(&mut v, range)
                        .max_decimals(2)
                        .text(format!("{} {label}", layer.name)),
                )
                .on_hover_text(hint);
            if response.changed() && (v - old).abs() > 1e-9 {
                let v = (v * 1000.0).round() / 1000.0;
                push(edits, session, label, key, json!(v));
            }
        }
    }
    // Actions.
    ui.horizontal(|ui| {
        ui.menu_button(format!("Replace {}", layer.name), |ui| {
            ui.set_max_height(360.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (a, n, name) in library {
                    let current = *a == albedo && outside.is_none();
                    let thumb = session.blocks.caches.palette.ground(ui.ctx(), a);
                    let button = match thumb {
                        Some(id) => {
                            egui::Button::image_and_text((id, vec2(28.0, 28.0)), name.as_str())
                        }
                        None => egui::Button::new(name.as_str()),
                    };
                    if ui.add(button.selected(current)).clicked() {
                        lab.remove(path, i);
                        if !current {
                            edits.push(edit(
                                session,
                                &format!("{} texture", layer.name),
                                vec![
                                    set(path, format!("{}/albedo", layer.pointer), json!(a)),
                                    set(path, format!("{}/normal", layer.pointer), json!(n)),
                                ],
                                None,
                            ));
                        }
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("From disk…").clicked() {
                    lab.target = i;
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title("A ground texture's folder")
                        .pick_folder()
                    {
                        lab.path = folder.display().to_string();
                    }
                    ui.close();
                }
            });
        });
        if outside.as_ref().is_some_and(|o| o.1.is_none())
            && ui
                .button(format!("Keep {} as asset…", layer.name))
                .on_hover_text("Write it into the package as a ground texture")
                .clicked()
            && let Some(p) = lab.preview(path, i)
        {
            lab.keep = Some(Keep {
                map: session.path("map.json"),
                biome: path.to_string(),
                layer: i,
                name: super::outside::slug(&p.name),
                license: String::new(),
            });
        }
        if outside.is_some()
            && ui
                .button(format!("Remove outside {}", layer.name))
                .on_hover_text("Show the layer's own texture again")
                .clicked()
        {
            lab.remove(path, i);
        }
    });
}

/// Trying a texture from disk: where it is, which layer it goes into, its normal's
/// convention, Load.
fn outside_section(
    ui: &mut Ui,
    lab: &mut Lab,
    path: &str,
    list: &[super::Layer<'_>],
    pack: Option<&canopy_assets::Pack>,
) {
    ui.label(crate::widgets::eyebrow("Try a texture from disk"));
    ui.add_space(4.0);
    ui.add(
        egui::TextEdit::singleline(&mut lab.path)
            .hint_text("Folder or files on disk")
            .desired_width(f32::INFINITY),
    );
    ui.horizontal(|ui| {
        if ui.button("Folder…").clicked()
            && let Some(folder) = rfd::FileDialog::new()
                .set_title("A ground texture's folder")
                .pick_folder()
        {
            lab.path = folder.display().to_string();
        }
        if ui.button("Files…").clicked()
            && let Some(files) = rfd::FileDialog::new()
                .set_title("A ground texture's maps")
                .add_filter("Pictures", &["png", "jpg", "jpeg", "webp"])
                .pick_files()
        {
            lab.path = files
                .iter()
                .map(|f| f.display().to_string())
                .collect::<Vec<_>>()
                .join("\n");
        }
    });
    lab.target = lab.target.min(list.len().saturating_sub(1));
    ui.horizontal(|ui| {
        ui.label(RichText::new("Into").size(11.5).color(MUTED));
        egui::ComboBox::from_id_salt("ground-outside-layer")
            .selected_text(list[lab.target].name.as_str())
            .show_ui(ui, |ui| {
                for (i, layer) in list.iter().enumerate() {
                    ui.selectable_value(&mut lab.target, i, layer.name.as_str());
                }
            });
        ui.label(RichText::new("Normal").size(11.5).color(MUTED));
        let name = |flip: Option<bool>| match flip {
            None => "By its name",
            Some(true) => "OpenGL",
            Some(false) => "DirectX",
        };
        egui::ComboBox::from_id_salt("ground-outside-normal")
            .selected_text(name(lab.flip))
            .show_ui(ui, |ui| {
                for flip in [None, Some(true), Some(false)] {
                    ui.selectable_value(&mut lab.flip, flip, name(flip));
                }
            });
    });
    ui.horizontal(|ui| {
        let busy = lab.busy();
        let load = ui
            .add_enabled(
                !busy && !lab.path.trim().is_empty(),
                egui::Button::new("Load texture"),
            )
            .on_hover_text("Show it in the layer's place, in memory only");
        if load.clicked() {
            let layer = list[lab.target].value;
            let target = match pack {
                Some(pack) => super::target_of(
                    pack,
                    layer["albedo"].as_str().unwrap_or_default(),
                    layer["normal"].as_str().unwrap_or_default(),
                ),
                None => super::outside::Target::default(),
            };
            let target_layer = lab.target;
            lab.load(path, target_layer, target);
        }
        if busy {
            ui.spinner();
        }
    });
    if let Some((text, error)) = &lab.status {
        ui.label(
            RichText::new(text)
                .size(11.0)
                .color(if *error { ERROR } else { MUTED }),
        );
    }
}

/// Keep's confirmation: the licence warning, the asset's name and licence, Keep.
fn keep_section(ui: &mut Ui, lab: &mut Lab) {
    let Some(keep) = &mut lab.keep else {
        return;
    };
    ui.add_space(6.0);
    let mut confirmed = false;
    let mut cancel = false;
    Frame::new()
        .fill(Color32::from_rgb(0x2a, 0x22, 0x10))
        .stroke(Stroke::new(1.0, DIRTY))
        .corner_radius(6)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Keep as asset")
                    .size(13.0)
                    .color(TEXT)
                    .strong(),
            );
            ui.label(
                RichText::new(
                    "Keep it only if its licence allows it in this repository and in the \
                     game's moddable data: it is written into the package as a ground \
                     texture and ships with the game.",
                )
                .size(11.5)
                .color(DIRTY),
            );
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(&mut keep.name)
                    .hint_text("Asset name")
                    .desired_width(f32::INFINITY),
            );
            ui.add(
                egui::TextEdit::singleline(&mut keep.license)
                    .hint_text("Its source and licence")
                    .desired_width(f32::INFINITY),
            );
            let name = super::outside::slug(&keep.name);
            let ready = !name.is_empty() && !keep.license.trim().is_empty();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(ready, crate::widgets::primary("Keep texture"))
                    .on_disabled_hover_text("Give it a name and its licence")
                    .clicked()
                {
                    keep.name = name;
                    confirmed = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    if cancel {
        lab.keep = None;
    }
    if confirmed
        && let Some(keep) = lab.keep.take()
        && let Some(p) = lab.preview(&keep.biome, keep.layer)
    {
        let request = KeepRequest {
            title: p.name.replace(['_', '-'], " "),
            albedo: p.albedo.clone(),
            normal: p.normal.clone(),
            size: p.size,
            keep,
        };
        lab.requests.push(request);
    }
}
