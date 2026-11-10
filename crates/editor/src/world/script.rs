//! The map's mission script (`mission.lua`, docs/campaign.md) in a plain text view
//! (D142): the Map panel's Lua button opens it over the editor; what is typed is an edit of
//! the script document like any other (undo takes it back, Save writes the file). A map
//! without a script gets an empty one on request, and a mission section when it has none
//! (the game runs a script only on a mission map).

use crate::document::Command;
use crate::map::Session;
use crate::map::view::{Docs, step};
use crate::tabs::Edit;
use crate::theme::*;
use canopy_content::map::package::MISSION_SCRIPT;
use egui::{Frame, Id, Margin, RichText, Stroke, Ui, vec2};
use serde_json::{Value, json};

/// The Map panel's script section: the Lua button, or the button that makes a script.
pub(super) fn section(ui: &mut Ui, session: &mut Session, docs: &Docs, edits: &mut Vec<Edit>) {
    match &docs.script {
        Some(script) => {
            let lines = script.lines().count();
            ui.horizontal(|ui| {
                if ui
                    .button("Lua")
                    .on_hover_text("Open the mission script")
                    .clicked()
                {
                    session.blocks.script_open = true;
                }
                ui.label(
                    RichText::new(format!(
                        "{MISSION_SCRIPT}, {lines} line{}",
                        if lines == 1 { "" } else { "s" }
                    ))
                    .size(11.0)
                    .color(MUTED),
                );
            });
        }
        None => {
            ui.horizontal(|ui| {
                let mission = docs.map.get("mission").is_some_and(Value::is_object);
                let hint = if mission {
                    "Make an empty mission script and open it"
                } else {
                    "Make an empty mission script and open it; the map becomes a mission"
                };
                if ui.button("Lua").on_hover_text(hint).clicked() {
                    let mut commands = vec![Command::Create {
                        document: session.path(MISSION_SCRIPT),
                        value: Value::String(String::new()),
                    }];
                    if !mission {
                        commands.push(Command::Set {
                            document: session.path("map.json"),
                            pointer: "/mission".into(),
                            value: json!({"regions": []}),
                            at: None,
                        });
                    }
                    edits.push(step(session, "New mission script", commands));
                    session.blocks.script_open = true;
                }
                ui.label(RichText::new("No script yet").size(11.0).color(MUTED));
            });
        }
    }
}

/// The script's view, over the editor while it is open.
pub(super) fn window(ctx: &egui::Context, session: &mut Session, docs: &Docs) -> Option<Edit> {
    if !session.blocks.script_open {
        return None;
    }
    let Some(script) = &docs.script else {
        // Made this frame: it shows once the store holds it.
        return None;
    };
    let mut text = script.clone();
    let mut close = false;
    let name = docs.package["name"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let height = (ctx.content_rect().height() - 220.0).clamp(240.0, 760.0);
    let response = egui::Modal::new(Id::new(("mission-script", &session.root)))
        .backdrop_color(egui::Color32::from_black_alpha(150))
        .frame(
            Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(10)
                .inner_margin(Margin::same(14)),
        )
        .show(ctx, |ui| {
            ui.set_width(820.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(MISSION_SCRIPT)
                        .size(14.0)
                        .color(TEXT)
                        .strong(),
                );
                ui.label(RichText::new(&name).size(12.0).color(MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(8.0);
            Frame::new()
                .fill(BG)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(6)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let field = ui.add_sized(
                                vec2(ui.available_width(), height),
                                egui::TextEdit::multiline(&mut text)
                                    .code_editor()
                                    .frame(Frame::NONE)
                                    .margin(Margin::same(10))
                                    .lock_focus(true)
                                    .hint_text("function on_start()\nend"),
                            );
                            field.widget_info(|| {
                                egui::WidgetInfo::text_edit(true, "", &text, "Mission script")
                            });
                        });
                });
            ui.add_space(6.0);
            ui.label(
                RichText::new("Typing is an edit: undo takes it back, Save writes the file.")
                    .size(11.0)
                    .color(FAINT),
            );
        });
    if close || response.should_close() {
        session.blocks.script_open = false;
    }
    (text != *script).then(|| {
        let document = session.path(MISSION_SCRIPT);
        let mut edit = step(
            session,
            "Edit the script",
            vec![Command::Set {
                document: document.clone(),
                pointer: String::new(),
                value: Value::String(text),
                at: None,
            }],
        );
        edit.merge = Some(document);
        edit
    })
}
