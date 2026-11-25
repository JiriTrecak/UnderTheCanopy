//! Each editor's Overview (docs/editor.md, M2): what a form cannot show. A unit's stats,
//! abilities and who trains it; what a building trains and researches; an ability's rank
//! table, cast timeline and who binds it; an effect's layers; a race's roster. Changes
//! come back as [`Change`]s and links as ids to open, like the forms'.
//!
//! What it shows comes from the checked [`Content`] (the typed definitions, names from the
//! text library), so it reads as the game does; the document's JSON is read only where a
//! control writes it (bindings, outputs, ranks) and for an asset's own files.

use crate::document::Command;
use crate::forms::Change;
use crate::references::Use;
use crate::theme::*;
use crate::widgets::eyebrow;
use canopy_content::Content;
use canopy_content::abilities::{Amount, TargetingKind};
use canopy_content::game::{Cost, Creation, Definition, Kind};
use egui::{ComboBox, DragValue, Grid, Margin, RichText, TextEdit, Ui};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Ticks a second (the simulation's 25 ms step).
const TICKS: f64 = 40.0;

/// What an element is called and where it lives, by id.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub document: String,
}

pub struct Overview<'a> {
    pub document: &'a str,
    /// Every element by id.
    pub index: &'a BTreeMap<String, Entry>,
    /// Uses of this element's id elsewhere.
    pub uses: &'a [Use],
    pub changes: Vec<Change>,
    /// Ids to open (links).
    pub opens: Vec<String>,
    /// A new element to create, with its id started (the shell opens the dialog).
    pub create: Option<String>,
    /// A unit to try this ability with in a test match (Try it).
    pub try_with: Option<String>,
    /// A unit to cast this ability on the stage (the ability's Stage view).
    pub stage_with: Option<String>,
    /// The package folder on disk (an asset's files are checked there).
    pub root: Option<&'a std::path::Path>,
    /// The content as the check last loaded it, unsaved edits included.
    pub content: Option<&'a Content>,
}

/// Whether `document` has an Overview.
pub fn has(document: &str) -> bool {
    use crate::library::DocKind;
    matches!(
        DocKind::of(document),
        DocKind::Unit
            | DocKind::Building
            | DocKind::Item
            | DocKind::Ability
            | DocKind::Effect
            | DocKind::Race
            | DocKind::Asset
    )
}

fn number(value: &Value, pointer: &str) -> Option<f64> {
    value.pointer(pointer).and_then(Value::as_f64)
}

fn text<'v>(value: &'v Value, pointer: &str) -> Option<&'v str> {
    value.pointer(pointer).and_then(Value::as_str)
}

fn seconds(ticks: f64) -> String {
    let s = ticks / TICKS;
    if (s - s.round()).abs() < 0.005 {
        format!("{s:.0} s")
    } else {
        format!("{s:.2} s")
    }
}

/// What making it costs and how long it takes.
fn price(creation: Option<&Creation>) -> Option<(&[Cost], u32)> {
    match creation? {
        Creation::Construct {
            items, work_ticks, ..
        }
        | Creation::Train {
            items, work_ticks, ..
        }
        | Creation::Harvest {
            items, work_ticks, ..
        }
        | Creation::Plant { items, work_ticks } => Some((items.as_slice(), *work_ticks)),
    }
}

/// `value` as text, or a dash when there is none.
fn or_dash(value: Option<impl std::fmt::Display>) -> String {
    value.map_or("–".into(), |v| v.to_string())
}

/// Shown where the numbers wait for a check that passes.
const UNCHECKED: &str = "Its numbers show once the check passes.";

impl<'a> Overview<'a> {
    pub fn new(document: &'a str, index: &'a BTreeMap<String, Entry>, uses: &'a [Use]) -> Self {
        Self {
            document,
            index,
            uses,
            changes: Vec::new(),
            opens: Vec::new(),
            create: None,
            try_with: None,
            stage_with: None,
            root: None,
            content: None,
        }
    }

    /// This document's element as the check loaded it.
    fn definition(&self, value: &Value) -> Option<&'a Definition> {
        self.content?.definition(value.get("id")?.as_str()?)
    }

    /// An element's name: the library's (the text library's), else its id's last word.
    fn name_of(&self, id: &str) -> String {
        match self.index.get(id) {
            Some(entry) => entry.name.clone(),
            None => id.rsplit('.').next().unwrap_or(id).to_string(),
        }
    }

    /// A price as "425 Nectar · 100 Wood" and its time.
    fn cost(&self, creation: Option<&Creation>) -> String {
        let Some((items, ticks)) = price(creation) else {
            return "free".into();
        };
        let items: Vec<String> = items
            .iter()
            .map(|c| format!("{} {}", c.amount, self.name_of(c.item.as_str())))
            .collect();
        let items = if items.is_empty() {
            "free".to_string()
        } else {
            items.join(" · ")
        };
        format!("{items} · {}", seconds(f64::from(ticks)))
    }

    /// Whether `id` is a hero (its definition says `hero`).
    fn is_hero(&self, id: &str) -> bool {
        self.content
            .and_then(|c| c.definition(id))
            .is_some_and(|d| d.hero == Some(true))
    }

    pub fn show(&mut self, ui: &mut Ui, value: &Value) {
        ui.spacing_mut().item_spacing.y = 6.0;
        match self.document.split('/').next() {
            Some("units") => self.unit(ui, value),
            Some("buildings") => self.building(ui, value),
            Some("items") => self.item(ui, value),
            Some("abilities") => self.ability(ui, value),
            Some("effects") => self.effect(ui, value),
            Some("races") => self.race(ui, value),
            Some("assets") => self.asset(ui, value),
            _ => {}
        }
    }

    fn step(&mut self, label: &str, pointer: &str, commands: Vec<Command>, merge: bool) {
        self.changes.push(Change {
            label: label.to_string(),
            pointer: pointer.to_string(),
            commands,
            merge,
        });
    }

    fn set(&mut self, label: &str, pointer: &str, value: Value, merge: bool) {
        let command = Command::Set {
            document: self.document.to_string(),
            pointer: pointer.to_string(),
            value,
            at: None,
        };
        self.step(label, pointer, vec![command], merge);
    }

    /// A clickable element name that opens it.
    fn link(&mut self, ui: &mut Ui, id: &str) {
        let (label, known) = match self.index.get(id) {
            Some(entry) => (entry.name.clone(), true),
            None => (id.to_string(), false),
        };
        let text = RichText::new(label).color(if known { SOFT } else { ERROR });
        let response = ui
            .add(egui::Label::new(text).sense(egui::Sense::click()))
            .on_hover_text(if known {
                format!("Open {id}")
            } else {
                format!("{id} is not an element")
            });
        if known {
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                self.opens.push(id.to_string());
            }
        }
    }

    fn card(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
        egui::Frame::new()
            .fill(RAISED)
            .stroke(egui::Stroke::new(1.0, BORDER))
            .corner_radius(8)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(eyebrow(title));
                ui.add_space(2.0);
                body(ui);
            });
        ui.add_space(6.0);
    }

    fn stats(ui: &mut Ui, id: &str, rows: &[(&str, String)]) {
        Grid::new(id)
            .num_columns(2)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                for (label, value) in rows {
                    ui.label(RichText::new(*label).color(MUTED).size(11.5));
                    ui.label(RichText::new(value).color(TEXT));
                    ui.end_row();
                }
            });
    }

    /// Where this element is named, as links (`filter` picks the uses by pointer).
    fn users(&mut self, ui: &mut Ui, filter: impl Fn(&Use) -> bool, none: &str) {
        let mut documents: Vec<&str> = self
            .uses
            .iter()
            .filter(|u| u.document != self.document && filter(u))
            .map(|u| u.document.as_str())
            .collect();
        documents.dedup();
        if documents.is_empty() {
            ui.label(RichText::new(none).color(FAINT).size(11.5));
        }
        // Each document's element, by its id.
        let ids: Vec<String> = documents
            .iter()
            .filter_map(|d| {
                self.index
                    .iter()
                    .find(|(_, e)| e.document == *d)
                    .map(|(id, _)| id.clone())
            })
            .collect();
        ui.horizontal_wrapped(|ui| {
            for id in ids {
                self.link(ui, &id);
            }
        });
    }

    fn unit(&mut self, ui: &mut Ui, value: &Value) {
        let definition = self.definition(value);
        let hero = value.get("hero").and_then(Value::as_bool).unwrap_or(false);
        let rows = definition.map(|d| self.unit_rows(d));
        Self::card(ui, if hero { "Hero" } else { "Unit" }, |ui| match &rows {
            Some(rows) => Self::stats(ui, "unit-stats", rows),
            None => {
                ui.label(RichText::new(UNCHECKED).color(FAINT).size(11.5));
            }
        });
        let levels = definition
            .and_then(|d| d.behaviors.progression.as_ref())
            .map(|p| &p.levels)
            .filter(|_| hero);
        if let Some(levels) = levels {
            Self::card(ui, "Levels", |ui| {
                Grid::new("levels")
                    .striped(false)
                    .spacing([18.0, 4.0])
                    .show(ui, |ui| {
                        for head in ["Level", "Experience", "Health", "Damage", "Armour", "Mana"] {
                            ui.label(RichText::new(head).color(FAINT).size(11.0));
                        }
                        ui.end_row();
                        for (i, level) in levels.iter().enumerate() {
                            ui.label(RichText::new(format!("{}", i + 1)).color(MUTED));
                            for v in [
                                level.experience,
                                level.max_hp,
                                level.damage,
                                level.armor,
                                level.max_mana,
                            ] {
                                ui.label(v.to_string());
                            }
                            ui.end_row();
                        }
                    });
            });
        }
        self.bindings(ui, value, hero);
        let me = self;
        Self::card(ui, "Trained by", |ui| {
            me.users(
                ui,
                |u| u.pointer.contains("/production/outputs"),
                "Nothing trains it.",
            )
        });
    }

    /// A unit's stats as the game reads them.
    fn unit_rows(&self, d: &Definition) -> Vec<(&'static str, String)> {
        let mut rows = vec![
            ("Health", or_dash(d.body.as_ref().map(|b| b.max_hp))),
            (
                "Armour",
                d.body.as_ref().map_or("–".into(), |b| {
                    format!("{} {}", b.armor, self.name_of(b.armor_type.as_str()))
                }),
            ),
        ];
        if let Some(combat) = &d.behaviors.combat {
            let cooldown = f64::from(combat.cooldown_ticks);
            let dps = if cooldown > 0.0 {
                f64::from(combat.damage) * TICKS / cooldown
            } else {
                0.0
            };
            rows.push((
                "Damage",
                format!(
                    "{} {} every {} ({dps:.1} a second)",
                    combat.damage,
                    self.name_of(combat.damage_type.as_str()),
                    seconds(cooldown)
                ),
            ));
            rows.push(("Range", combat.range.to_string()));
        }
        rows.push((
            "Speed",
            or_dash(d.behaviors.movement.as_ref().map(|m| m.speed)),
        ));
        rows.push(("Sight", or_dash(d.vision)));
        rows.push(("Supply", or_dash(d.supply_cost)));
        rows.push(("Cost", self.cost(d.creation.as_ref())));
        rows
    }

    /// A unit's abilities: hotkeys, links, removing one, binding another.
    fn bindings(&mut self, ui: &mut Ui, value: &Value, hero: bool) {
        let bindings = value
            .pointer("/behaviors/abilities/bindings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut remove = None;
        let mut bind = None;
        let mut create = false;
        let abilities: Vec<String> = self
            .content
            .map(|c| c.abilities.abilities.as_slice())
            .unwrap_or_default()
            .iter()
            .map(|a| a.id.to_string())
            .filter(|id| !bindings.iter().any(|b| b["ability"] == **id))
            .collect();
        let me = &mut *self;
        Self::card(ui, "Abilities", |ui| {
            if bindings.is_empty() {
                ui.label(RichText::new("No abilities.").color(FAINT).size(11.5));
            }
            for (i, binding) in bindings.iter().enumerate() {
                ui.horizontal(|ui| {
                    let key = binding
                        .pointer("/command/hotkey")
                        .and_then(Value::as_str)
                        .unwrap_or("·");
                    ui.label(
                        RichText::new(key)
                            .monospace()
                            .color(TEXT)
                            .background_color(SELECTED),
                    );
                    if let Some(id) = binding.get("ability").and_then(Value::as_str) {
                        me.link(ui, id);
                    }
                    let hidden = binding
                        .get("controls")
                        .and_then(Value::as_array)
                        .is_some_and(|c| !c.iter().any(|v| v == "player"));
                    if hidden {
                        ui.label(RichText::new("AI only").color(FAINT).size(11.0));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Unbind").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            ui.horizontal(|ui| {
                ComboBox::from_id_salt(("bind", me.document))
                    .selected_text(RichText::new("+ Bind an ability").color(FAINT).size(11.5))
                    .width(220.0)
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        for id in &abilities {
                            let name = me.index.get(id).map_or(id.as_str(), |e| e.name.as_str());
                            if ui.selectable_label(false, name).on_hover_text(id).clicked() {
                                bind = Some(id.clone());
                            }
                        }
                    });
                if ui.button("New ability…").clicked() {
                    create = true;
                }
            });
        });
        if let Some(i) = remove {
            let pointer = format!("/behaviors/abilities/bindings/{i}");
            let command = Command::Remove {
                document: self.document.to_string(),
                pointer: pointer.clone(),
            };
            self.step("Unbind an ability", &pointer, vec![command], false);
        }
        if let Some(id) = bind {
            let binding = new_binding(&bindings, &id, hero);
            let command = if value.pointer("/behaviors/abilities").is_some() {
                Command::Insert {
                    document: self.document.to_string(),
                    pointer: "/behaviors/abilities/bindings".into(),
                    index: bindings.len(),
                    value: binding,
                }
            } else {
                Command::Set {
                    document: self.document.to_string(),
                    pointer: "/behaviors/abilities".into(),
                    value: json!({"maxMana": 200, "manaRegenPerSecond": 1, "bindings": [binding]}),
                    at: None,
                }
            };
            self.step(
                &format!("Bind {id}"),
                "/behaviors/abilities/bindings",
                vec![command],
                false,
            );
        }
        if create {
            let tail = value
                .get("id")
                .and_then(Value::as_str)
                .and_then(|id| id.rsplit('.').next())
                .unwrap_or("new");
            self.create = Some(format!("ability.{tail}."));
        }
    }

    fn building(&mut self, ui: &mut Ui, value: &Value) {
        let rows = self.definition(value).map(|d| {
            vec![
                ("Health", or_dash(d.body.as_ref().map(|b| b.max_hp))),
                ("Cost", self.cost(d.creation.as_ref())),
                (
                    "Footprint",
                    or_dash(
                        d.footprint
                            .as_ref()
                            .map(|f| format!("{} × {}", f.width, f.depth)),
                    ),
                ),
                ("Sight", or_dash(d.vision)),
            ]
        });
        Self::card(ui, "Building", |ui| match &rows {
            Some(rows) => Self::stats(ui, "building-stats", rows),
            None => {
                ui.label(RichText::new(UNCHECKED).color(FAINT).size(11.5));
            }
        });
        let content = self.content;
        let trainable: Vec<String> = content
            .map(|c| c.definitions.as_slice())
            .unwrap_or_default()
            .iter()
            .filter(|d| matches!(d.kind, Kind::Unit | Kind::Item))
            .map(|d| d.id.to_string())
            .collect();
        let research: Vec<String> = content
            .map(|c| c.rules.research.keys().map(ToString::to_string).collect())
            .unwrap_or_default();
        self.outputs(ui, value, "Trains", "production", &trainable);
        self.outputs(ui, value, "Researches", "research", &research);
        let me = self;
        Self::card(ui, "Built by", |ui| {
            me.users(
                ui,
                |u| u.pointer.contains("construction") || u.pointer.contains("roster"),
                "No race lists it.",
            )
        });
    }

    /// A building's `behaviors.<key>.outputs`: links, removing, adding from a picker.
    fn outputs(&mut self, ui: &mut Ui, value: &Value, title: &str, key: &str, offered: &[String]) {
        let pointer = format!("/behaviors/{key}/outputs");
        let Some(outputs) = value.pointer(&pointer).and_then(Value::as_array).cloned() else {
            return;
        };
        let choices: Vec<&String> = offered
            .iter()
            .filter(|id| !outputs.iter().any(|o| o == *id))
            .collect();
        let mut remove = None;
        let mut add = None;
        let me = &mut *self;
        Self::card(ui, title, |ui| {
            for (i, output) in outputs.iter().enumerate() {
                ui.horizontal(|ui| {
                    if let Some(id) = output.as_str() {
                        me.link(ui, id);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            ComboBox::from_id_salt(("outputs", me.document, key))
                .selected_text(RichText::new("+ Add").color(FAINT).size(11.5))
                .width(220.0)
                .height(320.0)
                .show_ui(ui, |ui| {
                    for id in &choices {
                        let name = me.name_of(id);
                        if ui
                            .selectable_label(false, name)
                            .on_hover_text(id.as_str())
                            .clicked()
                        {
                            add = Some((*id).clone());
                        }
                    }
                });
        });
        if let Some(i) = remove {
            let at = format!("{pointer}/{i}");
            let command = Command::Remove {
                document: self.document.to_string(),
                pointer: at.clone(),
            };
            self.step(&format!("Remove from {title}"), &at, vec![command], false);
        }
        if let Some(id) = add {
            let command = Command::Insert {
                document: self.document.to_string(),
                pointer: pointer.clone(),
                index: outputs.len(),
                value: Value::String(id.clone()),
            };
            self.step(&format!("Add {id}"), &pointer, vec![command], false);
        }
    }

    fn asset(&mut self, ui: &mut Ui, value: &Value) {
        let kind = text(value, "/kind").unwrap_or("asset").to_string();
        let mut rows = vec![("Kind", kind.clone())];
        if let Some(race) = text(value, "/race") {
            rows.push(("Race", race.to_string()));
        }
        if let Some(scale) = number(value, "/display/scale") {
            rows.push(("Scale in game", format!("{scale}")));
        }
        if value.pointer("/display/character").and_then(Value::as_bool) == Some(true) {
            rows.push(("Animated", "character".to_string()));
        }
        if let Some(mode) = text(value, "/capabilities/teamColor/mode") {
            rows.push(("Team colour", mode.to_string()));
        }
        let clips = value
            .pointer("/capabilities/animations")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        if clips > 0 {
            rows.push(("Animations", format!("{clips}")));
        }
        Self::card(ui, &kind, |ui| Self::stats(ui, "asset-stats", &rows));
        // Its files: `<role>.<format>` or `<role>_<n>.<format>`, beside asset.json.
        let folder = self.document.trim_end_matches("asset.json");
        let files: Vec<(String, bool, Option<u64>)> = crate::assets::asset_files(value)
            .into_iter()
            .map(|name| {
                let role = name.split(['.', '_']).next().unwrap_or_default();
                let working = matches!(
                    role,
                    "source" | "recipe" | "build" | "generation" | "reference"
                );
                let size = self
                    .root
                    .and_then(|root| std::fs::metadata(root.join(folder).join(&name)).ok())
                    .map(|m| m.len());
                (name, working, size)
            })
            .collect();
        let root = self.root.is_some();
        Self::card(ui, "Files", |ui| {
            if files.is_empty() {
                ui.label(RichText::new("It lists no files.").color(FAINT).size(11.5));
            }
            for (name, working, size) in &files {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).monospace().size(11.5).color(SOFT));
                    let (text, colour) = match size {
                        Some(bytes) if *bytes >= 1 << 20 => (
                            format!("{:.1} MB", *bytes as f64 / f64::from(1 << 20)),
                            MUTED,
                        ),
                        Some(bytes) => {
                            (format!("{:.0} KB", (*bytes as f64 / 1024.0).ceil()), MUTED)
                        }
                        None if root => ("missing".to_string(), DIRTY),
                        None => (String::new(), MUTED),
                    };
                    ui.label(RichText::new(text).size(11.0).color(colour));
                    if *working {
                        ui.label(
                            RichText::new("working file, not cooked")
                                .size(11.0)
                                .color(FAINT),
                        );
                    }
                });
            }
        });
        let animations: Vec<(String, String, bool)> = value
            .pointer("/capabilities/animations")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|a| {
                Some((
                    a.get("semantic")?.as_str()?.to_string(),
                    a.get("clip")?.as_str()?.to_string(),
                    a.get("loop").and_then(Value::as_bool).unwrap_or(false),
                ))
            })
            .collect();
        if !animations.is_empty() {
            Self::card(ui, "Animations", |ui| {
                for (semantic, clip, looping) in &animations {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(semantic).size(11.5).color(TEXT));
                        ui.label(
                            RichText::new(format!("clip {clip}"))
                                .monospace()
                                .size(11.0)
                                .color(MUTED),
                        );
                        if *looping {
                            ui.label(RichText::new("loops").size(11.0).color(FAINT));
                        }
                    });
                }
                ui.label(
                    RichText::new("Play any clip under the preview.")
                        .size(11.0)
                        .color(FAINT),
                );
            });
        }
        let me = self;
        Self::card(ui, "Used by", |ui| {
            me.users(ui, |_| true, "Nothing names it: an unused asset.")
        });
    }

    fn item(&mut self, ui: &mut Ui, value: &Value) {
        let definition = self.definition(value);
        let effect = definition
            .and_then(|d| d.item_effect.as_ref())
            .and_then(|e| serde_json::to_value(e).ok())
            .unwrap_or(Value::Null);
        let kind = effect
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("item")
            .to_string();
        let rows = definition.map(|d| {
            let mut rows = vec![
                ("Tier", or_dash(d.item_tier)),
                ("Stack", or_dash(d.stack_limit)),
            ];
            if let Some(effect) = effect.as_object() {
                for (key, v) in effect {
                    if v.as_f64().is_some_and(|n| n != 0.0) {
                        rows.push((key.as_str(), v.to_string()));
                    }
                }
            }
            rows
        });
        Self::card(ui, &kind, |ui| match &rows {
            Some(rows) => Self::stats(ui, "item-stats", rows),
            None => {
                ui.label(RichText::new(UNCHECKED).color(FAINT).size(11.5));
            }
        });
        let me = self;
        Self::card(ui, "Found in", |ui| {
            me.users(ui, |_| true, "Nothing names it.")
        });
    }

    fn ability(&mut self, ui: &mut Ui, value: &Value) {
        self.ranks(ui, value);
        // The cast drawn to scale: prepare, channel, recover; then the cooldown; numbers
        // that depend on the rank at rank 1.
        let ability = value
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| self.content?.abilities.ability(id));
        let Some(ability) = ability else {
            Self::card(ui, "Cast", |ui| {
                ui.label(RichText::new(UNCHECKED).color(FAINT).size(11.5));
            });
            self.binders(ui);
            return;
        };
        let rank = ability.ranks.first().cloned().unwrap_or_default();
        let at = |amount: &Amount| amount.at(&rank).unwrap_or(0) as f64;
        let cast = &ability.cast;
        let prepare = f64::from(cast.prepare_ticks);
        let recover = f64::from(cast.recover_ticks);
        let channel = cast
            .channel
            .as_ref()
            .map_or(0.0, |c| at(&c.waves) * at(&c.interval_ticks));
        let cooldown = at(&cast.cooldown.ticks);
        let mana = at(&cast.cost.amount);
        Self::card(ui, "Cast", |ui| {
            let total = (prepare + channel + recover).max(1.0);
            let (rect, _) = ui
                .allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::hover());
            let painter = ui.painter();
            let mut x = rect.left();
            for (ticks, label, color) in [
                (prepare, "Prepare", STRONG),
                (channel, "Channel", CONTROL),
                (recover, "Recover", SELECTED),
            ] {
                if ticks <= 0.0 {
                    continue;
                }
                let w = rect.width() * (ticks / total) as f32;
                let r = egui::Rect::from_min_size(
                    egui::pos2(x, rect.top()),
                    egui::vec2(w, rect.height()),
                );
                painter.rect_filled(r, 4, color);
                painter.text(
                    r.left_center() + egui::vec2(6.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    format!("{label} {}", seconds(ticks)),
                    egui::FontId::proportional(10.5),
                    TEXT,
                );
                x += w;
            }
            painter.line_segment(
                [
                    egui::pos2(
                        rect.left() + rect.width() * (prepare / total) as f32,
                        rect.top() - 3.0,
                    ),
                    egui::pos2(
                        rect.left() + rect.width() * (prepare / total) as f32,
                        rect.bottom() + 3.0,
                    ),
                ],
                egui::Stroke::new(2.0, TEXT),
            );
            let mut rows = vec![("Release", format!("after {}", seconds(prepare)))];
            rows.push(("Cooldown", seconds(cooldown)));
            if mana > 0.0 {
                rows.push(("Mana", format!("{mana:.0} (rank 1)")));
            }
            Self::stats(ui, "cast-stats", &rows);
        });
        let targeting = &ability.targeting;
        let words = {
            let relations: Vec<String> = targeting
                .relations
                .iter()
                .filter_map(|r| serde_json::to_value(r).ok()?.as_str().map(str::to_string))
                .collect();
            let range = at(&targeting.range);
            let mut s = format!(
                "{} · {}",
                match targeting.kind {
                    TargetingKind::Caster => "On the caster",
                    TargetingKind::Point => "On a point",
                    TargetingKind::Unit => "On a unit",
                },
                if relations.is_empty() {
                    "anyone".to_string()
                } else {
                    relations.join(", ")
                }
            );
            if range > 0.0 {
                s.push_str(&format!(" · range {range}"));
            }
            if let Some(radius) = &targeting.radius {
                s.push_str(&format!(" · radius {}", at(radius)));
            }
            s
        };
        Self::card(ui, "Targeting", |ui| {
            ui.label(RichText::new(words).color(TEXT));
        });
        self.binders(ui);
    }

    /// The units that bind this ability.
    fn binders(&mut self, ui: &mut Ui) {
        // The units that bind it, each with Stage (it casts this on test targets in the
        // Stage view) and Try it (a test match where it casts this).
        let mut binders: Vec<String> = self
            .uses
            .iter()
            .filter(|u| u.document != self.document && u.pointer.ends_with("/ability"))
            .filter_map(|u| {
                self.index
                    .iter()
                    .find(|(_, e)| e.document == u.document)
                    .map(|(id, _)| id.clone())
            })
            .collect();
        binders.dedup();
        let mut try_with = None;
        let mut stage_with = None;
        let me = &mut *self;
        Self::card(ui, "Bound by", |ui| {
            if binders.is_empty() {
                ui.label(RichText::new("No unit binds it.").color(FAINT).size(11.5));
            }
            for id in &binders {
                ui.horizontal(|ui| {
                    me.link(ui, id);
                    if ui
                        .small_button("Stage")
                        .on_hover_text("Cast it on test targets in the Stage view, this unit casting")
                        .clicked()
                    {
                        stage_with = Some(id.clone());
                    }
                    if ui
                        .small_button("Try it")
                        .on_hover_text("A test match: this unit near your start with allies and creeps around it")
                        .clicked()
                    {
                        try_with = Some(id.clone());
                    }
                });
            }
        });
        self.try_with = try_with;
        self.stage_with = stage_with;
    }

    /// The rank table: parameters by rank, each cell a number.
    fn ranks(&mut self, ui: &mut Ui, value: &Value) {
        let Some(ranks) = value.get("ranks").and_then(Value::as_array).cloned() else {
            return;
        };
        let mut names: Vec<String> = Vec::new();
        for rank in &ranks {
            if let Some(object) = rank.as_object() {
                for key in object.keys() {
                    if !names.contains(key) {
                        names.push(key.clone());
                    }
                }
            }
        }
        let mut sets = Vec::new();
        let mut add_rank = false;
        let mut drop_rank = None;
        let mut add_parameter = None;
        let document = self.document.to_string();
        Self::card(ui, "Ranks", |ui| {
            Grid::new(("ranks", &document))
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    ui.label("");
                    for (i, _) in ranks.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Rank {}", i + 1))
                                    .color(FAINT)
                                    .size(11.0),
                            );
                            if ranks.len() > 1
                                && ui
                                    .small_button("×")
                                    .on_hover_text("Remove this rank")
                                    .clicked()
                            {
                                drop_rank = Some(i);
                            }
                        });
                    }
                    ui.end_row();
                    for name in &names {
                        ui.label(RichText::new(name).color(MUTED).size(11.5));
                        for (i, rank) in ranks.iter().enumerate() {
                            match rank.get(name).and_then(Value::as_i64) {
                                Some(mut n) => {
                                    if ui.add(DragValue::new(&mut n).speed(0.2)).changed() {
                                        sets.push((format!("/ranks/{i}/{name}"), n));
                                    }
                                }
                                None => {
                                    if ui
                                        .small_button("+")
                                        .on_hover_text("Give this rank the parameter")
                                        .clicked()
                                    {
                                        sets.push((format!("/ranks/{i}/{name}"), 0));
                                    }
                                }
                            }
                        }
                        ui.end_row();
                    }
                });
            ui.horizontal(|ui| {
                if ui
                    .button("+ Rank")
                    .on_hover_text("A copy of the last rank")
                    .clicked()
                {
                    add_rank = true;
                }
                let id = egui::Id::new(("new-parameter", &document));
                let mut name = ui.data_mut(|d| d.get_temp::<String>(id).unwrap_or_default());
                ui.add(
                    TextEdit::singleline(&mut name)
                        .hint_text("New parameter")
                        .desired_width(130.0),
                );
                let valid = !name.trim().is_empty() && !names.contains(&name.trim().to_string());
                if ui
                    .add_enabled(valid, egui::Button::new("+ Parameter"))
                    .clicked()
                {
                    add_parameter = Some(name.trim().to_string());
                    name.clear();
                }
                ui.data_mut(|d| d.insert_temp(id, name));
            });
        });
        for (pointer, n) in sets {
            self.set(
                &format!("Set {}", pointer.rsplit('/').next().unwrap_or("")),
                &pointer,
                json!(n),
                true,
            );
        }
        if add_rank && let Some(last) = ranks.last() {
            let command = Command::Insert {
                document: self.document.to_string(),
                pointer: "/ranks".into(),
                index: ranks.len(),
                value: last.clone(),
            };
            self.step("Add a rank", "/ranks", vec![command], false);
        }
        if let Some(i) = drop_rank {
            let pointer = format!("/ranks/{i}");
            let command = Command::Remove {
                document: self.document.to_string(),
                pointer: pointer.clone(),
            };
            self.step(
                &format!("Remove rank {}", i + 1),
                &pointer,
                vec![command],
                false,
            );
        }
        if let Some(name) = add_parameter {
            let commands = (0..ranks.len())
                .map(|i| Command::Set {
                    document: self.document.to_string(),
                    pointer: format!("/ranks/{i}/{name}"),
                    value: json!(0),
                    at: None,
                })
                .collect();
            self.step(
                &format!("Add the rank parameter {name}"),
                "/ranks",
                commands,
                false,
            );
        }
    }

    fn effect(&mut self, ui: &mut Ui, value: &Value) {
        let effect = value.get("id").and_then(Value::as_str).and_then(|id| {
            let effects = &self.content?.effects;
            effects
                .binary_search_by(|e| e.id.as_str().cmp(id))
                .ok()
                .map(|i| &effects[i])
        });
        let Some(effect) = effect else {
            Self::card(ui, "Effect", |ui| {
                ui.label(RichText::new(UNCHECKED).color(FAINT).size(11.5));
            });
            let me = self;
            Self::card(ui, "Used by", |ui| {
                me.users(ui, |_| true, "Nothing plays it.")
            });
            return;
        };
        let duration = f64::from(effect.duration_ticks);
        Self::card(ui, "Effect", |ui| {
            Self::stats(
                ui,
                "effect-stats",
                &[
                    (
                        "Lasts",
                        if effect.looping {
                            format!("{} (loops)", seconds(duration))
                        } else {
                            seconds(duration)
                        },
                    ),
                    ("Layers", effect.layers.len().to_string()),
                ],
            );
        });
        // Each layer from its start to the effect's end, with what it draws, lights, places
        // or sounds.
        Self::card(ui, "Layers", |ui| {
            let total = duration.max(1.0);
            for layer in &effect.layers {
                let start = f64::from(layer.start_tick);
                let outputs: Vec<&str> = layer
                    .graph
                    .nodes
                    .iter()
                    .filter_map(|n| canopy_fx::flow::find(&n.kind))
                    .filter(|d| d.flow == canopy_fx::flow::Flow::Sink)
                    .map(|d| d.title)
                    .collect();
                let mut notes = outputs.join(" · ");
                if layer.sustain {
                    notes.push_str(" · sustains");
                }
                if layer.travel.is_some() {
                    notes.push_str(" · travels");
                }
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(layer.name.as_deref().unwrap_or(&layer.id))
                            .color(if layer.enabled { SOFT } else { FAINT })
                            .size(11.5),
                    );
                    ui.label(RichText::new(notes).color(FAINT).size(11.0));
                });
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 8.0),
                    egui::Sense::hover(),
                );
                let a = rect.left() + rect.width() * (start / total).min(1.0) as f32;
                ui.painter().rect_filled(rect, 3, SELECTED);
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(a, rect.top()),
                        egui::pos2(rect.right().max(a + 2.0), rect.bottom()),
                    ),
                    3,
                    if layer.enabled { MUTED } else { STRONG },
                );
            }
        });
        let me = self;
        Self::card(ui, "Used by", |ui| {
            me.users(ui, |_| true, "Nothing plays it.")
        });
    }

    fn race(&mut self, ui: &mut Ui, value: &Value) {
        let race = value
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| self.content?.rules.races.get(id));
        let Some(race) = race else {
            Self::card(ui, "Roster", |ui| {
                ui.label(RichText::new(UNCHECKED).color(FAINT).size(11.5));
            });
            return;
        };
        // The roster is one list of ids; it shows as heroes, units and buildings.
        let mut groups: [(&str, Vec<String>); 4] = [
            ("Heroes", Vec::new()),
            ("Units", Vec::new()),
            ("Buildings", Vec::new()),
            ("Other", Vec::new()),
        ];
        for id in &race.roster {
            let kind = self
                .content
                .and_then(|c| c.definition(id.as_str()))
                .map(|d| d.kind);
            let group = match kind {
                Some(Kind::Unit) if self.is_hero(id.as_str()) => 0,
                Some(Kind::Unit) => 1,
                Some(Kind::Building) => 2,
                _ => 3,
            };
            groups[group].1.push(id.to_string());
        }
        for (title, ids) in groups {
            if ids.is_empty() {
                continue;
            }
            let me = &mut *self;
            Self::card(ui, title, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for id in &ids {
                        me.link(ui, id);
                    }
                });
            });
        }
        if let Some(setup) = &race.starting_setup {
            let inventory: Vec<String> = setup
                .inventory
                .iter()
                .map(|(item, n)| format!("{n} {}", self.name_of(item.as_str())))
                .collect();
            let me = &mut *self;
            Self::card(ui, "Starting setup", |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(fort) = &setup.fort {
                        me.link(ui, fort.as_str());
                    }
                    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
                    for unit in &setup.units {
                        *counts.entry(unit.definition.as_str()).or_default() += 1;
                    }
                    for (id, n) in counts {
                        ui.label(RichText::new(format!("{n} ×")).color(FAINT));
                        me.link(ui, id);
                    }
                });
                if !inventory.is_empty() {
                    ui.label(RichText::new(inventory.join(" · ")).color(MUTED).size(11.5));
                }
            });
        }
    }
}

/// A new binding of `ability`: the next free hotkey and column, everyone may use it,
/// heroes learn it at levels 1, 3 and 5.
fn new_binding(bindings: &[Value], ability: &str, hero: bool) -> Value {
    let taken = |key: &str| {
        bindings
            .iter()
            .any(|b| b.pointer("/command/hotkey") == Some(&json!(key)))
    };
    let hotkey = ["Q", "W", "E", "R", "D", "F"]
        .into_iter()
        .find(|k| !taken(k))
        .unwrap_or("T");
    let column = (1..=5)
        .find(|c| {
            !bindings
                .iter()
                .any(|b| b.pointer("/command/column") == Some(&json!(c)))
        })
        .unwrap_or(5);
    let mut binding = json!({
        "id": ability.rsplit('.').next().unwrap_or(ability),
        "ability": ability,
        "initialRank": if hero { 0 } else { 1 },
        "controls": ["player", "ai", "scenario"],
        "command": {"hotkey": hotkey, "column": column},
        "ai": {"preference": "enemy", "intervalTicks": 20}
    });
    if hero {
        binding["learning"] = json!({"requiredLevels": [1, 3, 5]});
    }
    binding
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_bindings_take_the_next_free_hotkey_and_column() {
        let bindings = vec![
            json!({"ability": "ability.test.a", "command": {"hotkey": "Q", "column": 1}}),
            json!({"ability": "ability.test.b", "command": {"hotkey": "E", "column": 3}}),
        ];
        let hero = new_binding(&bindings, "ability.test.blast", true);
        assert_eq!(hero["command"], json!({"hotkey": "W", "column": 2}));
        assert_eq!(hero["learning"]["requiredLevels"], json!([1, 3, 5]));
        assert_eq!(hero["initialRank"], 0);
        let unit = new_binding(&[], "ability.test.blast", false);
        assert_eq!(unit["id"], "blast");
        assert_eq!(unit["initialRank"], 1);
        assert!(unit.get("learning").is_none());
    }
}
