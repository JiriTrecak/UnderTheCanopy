//! The shell's modal dialogs over the libraries: rename, delete, create an element, a
//! new map or campaign, and importing art or a StarCraft II map. Each dialog is a struct
//! whose `show` draws it and says what it decided ([`Outcome`]); the shell then does it.
//! Rename and delete follow the rules of `crate::ops`, which the tools share.

use super::*;

/// The dialog open over the editor.
pub(super) enum Dialog {
    Rename(Rename),
    Delete(Delete),
    Create(Create),
    Import(Import),
    ImportStarcraft(ImportStarcraft),
    NewCampaign(NewCampaign),
    NewMap(NewMap),
}

/// An element's id renamed, with every use of it.
pub(super) struct Rename {
    pub(super) document: String,
    pub(super) old: String,
    pub(super) new: String,
}

/// An element deleted, once nothing else uses it.
pub(super) struct Delete {
    pub(super) document: String,
    pub(super) id: String,
}

/// A new element of one of the editor's collections.
pub(super) struct Create {
    pub(super) kind: Kind,
    /// Index into the editor's sections.
    pub(super) section: usize,
    pub(super) folder: String,
    pub(super) id: String,
}

/// Art copied in as a new asset folder.
pub(super) struct Import {
    pub(super) source: String,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) folder: String,
}

/// A StarCraft II map imported as a new map package: the file, the maps found on
/// this machine (read once), the new id and folder.
pub(super) struct ImportStarcraft {
    pub(super) source: String,
    pub(super) found: crate::starcraft::Finding,
    pub(super) id: String,
    pub(super) folder: String,
}

/// A new campaign package in `campaigns/`: its id, name and race, and the races.
pub(super) struct NewCampaign {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) race: String,
    pub(super) races: Vec<(String, String)>,
}

/// A new map package in `maps/<group>/`.
pub(super) struct NewMap {
    pub(super) group: String,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) size: u32,
    pub(super) biome: String,
    pub(super) biomes: Vec<String>,
}

/// What a dialog decided: keep it open, close it, or what to do.
enum Outcome {
    Open,
    Close,
    Run(Edit),
    Reveal(String),
    Fail(String),
    Import(crate::assets::Import),
    Starcraft(String, String, String),
}

/// What the dialogs read: the store and what the shell knows of the package.
struct Cx<'a> {
    store: &'a mut Option<Store>,
    /// The uses of the element a rename or delete is about.
    uses: Vec<Use>,
    /// The content of the last check that passed.
    content: Option<Arc<canopy_content::Content>>,
    /// The base package's version (new packages depend on it).
    base_version: String,
    /// Every element id, sorted.
    ids: Vec<String>,
    current: Kind,
}

/// Whether `path` exists, or cannot be read (so nothing may be made there).
fn exists(store: &mut Option<Store>, path: &str) -> bool {
    store
        .as_mut()
        .is_some_and(|s| matches!(s.get(path), Ok(Some(_)) | Err(_)))
}

impl Shell {
    /// The open dialog (rename, delete, import, a new element, map or campaign) and what
    /// its answer does.
    pub(super) fn element_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let uses = match &dialog {
            Dialog::Rename(Rename { document, .. }) | Dialog::Delete(Delete { document, .. }) => {
                self.uses_of(&document.clone())
            }
            Dialog::Create(_)
            | Dialog::NewCampaign(_)
            | Dialog::NewMap(_)
            | Dialog::Import(_)
            | Dialog::ImportStarcraft(_) => Vec::new(),
        };
        let mut cx = Cx {
            content: self.checker.as_ref().and_then(|c| c.content().cloned()),
            base_version: self
                .package
                .as_ref()
                .map(|p| p.manifest.version.to_string())
                .unwrap_or_default(),
            ids: self.ids.clone(),
            current: self.current,
            uses,
            store: &mut self.store,
        };
        let modal = egui::Modal::new(Id::new("element-dialog"))
            .backdrop_color(egui::Color32::from_black_alpha(150))
            .frame(
                Frame::new()
                    .fill(RAISED)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::same(20)),
            );
        let mut outcome = Outcome::Open;
        let response = modal.show(ctx, |ui| {
            ui.set_width(420.0);
            outcome = match &mut dialog {
                Dialog::Rename(dialog) => dialog.show(ui, &mut cx),
                Dialog::Delete(dialog) => dialog.show(ui, &mut cx),
                Dialog::Import(dialog) => dialog.show(ui, &mut cx),
                Dialog::ImportStarcraft(dialog) => dialog.show(ui, &mut cx),
                Dialog::NewCampaign(dialog) => dialog.show(ui, &mut cx),
                Dialog::NewMap(dialog) => dialog.show(ui, &mut cx),
                Dialog::Create(dialog) => dialog.show(ui, &mut cx),
            };
        });
        if response.should_close() && matches!(outcome, Outcome::Open) {
            outcome = Outcome::Close;
        }
        match outcome {
            Outcome::Open => self.dialog = Some(dialog),
            Outcome::Close => {}
            Outcome::Reveal(document) => self.reveal_document(&document),
            Outcome::Fail(message) => self.say(message, true),
            Outcome::Starcraft(source, id, folder) => {
                match self.import_starcraft(&source, &id, &folder) {
                    Ok(report) => {
                        let notes = if report.warnings.is_empty() {
                            String::new()
                        } else {
                            format!(
                                " ({} notes: {})",
                                report.warnings.len(),
                                report.warnings.join("; ")
                            )
                        };
                        self.say(
                            format!("Imported {} as maps/{folder}/{id}.utcm{notes}", report.name),
                            false,
                        );
                        self.reveal_document(&format!("maps/{folder}/{id}.utcm/map.json"));
                    }
                    Err(error) => {
                        self.say(error, true);
                        self.dialog = Some(dialog);
                    }
                }
            }
            Outcome::Import(request) => match self.import_asset(&request) {
                Ok(document) => {
                    self.say(format!("Imported {}; cook to see it.", request.id), false);
                    self.reveal_document(&document);
                }
                Err(error) => {
                    self.say(error, true);
                    self.dialog = Some(dialog);
                }
            },
            Outcome::Run(edit) => {
                let context = edit.context.clone();
                self.run(edit);
                if let Ok(package) = self.package.clone() {
                    self.refresh_libraries(&package);
                }
                self.reveal(&context);
            }
        }
    }
}

impl Rename {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Outcome {
        let Rename { document, old, new } = self;
        let current = cx.current;
        let editor_of = |document: &str| Kind::of_document(document).unwrap_or(current);
        let Cx {
            store, uses, ids, ..
        } = cx;
        let mut outcome = Outcome::Open;
        ui.label(RichText::new("Rename id").size(14.0).color(TEXT));
        ui.label(RichText::new(old.as_str()).monospace().color(SOFT));
        ui.add_space(6.0);
        ui.add(
            TextEdit::singleline(new)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        let problem = crate::ops::rename_problem(old, new, ids);
        let places = uses.len();
        let files = {
            let mut d: Vec<&str> = uses.iter().map(|u| u.document.as_str()).collect();
            d.dedup();
            d.len()
        };
        ui.label(
            RichText::new(match &problem {
                Some(p) => p.clone(),
                None => format!("Changes {places} uses in {files} documents, in one undo step."),
            })
            .color(if problem.is_some() { FAINT } else { MUTED })
            .size(11.0),
        );
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(problem.is_none(), primary("Rename"))
                .clicked()
            {
                let values = |d: &str| store.as_mut().and_then(|s| s.value(d));
                outcome = match crate::ops::rename(
                    document,
                    old,
                    new,
                    ids,
                    uses,
                    editor_of(document),
                    values,
                ) {
                    Ok(edit) => Outcome::Run(edit),
                    Err(error) => Outcome::Fail(error),
                };
            }
            if ui.button("Cancel").clicked() {
                outcome = Outcome::Close;
            }
        });
        outcome
    }
}

impl Delete {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Outcome {
        let Delete { document, id } = self;
        let current = cx.current;
        let editor_of = |document: &str| Kind::of_document(document).unwrap_or(current);
        let Cx { uses, .. } = cx;
        let mut outcome = Outcome::Open;
        let elsewhere = crate::ops::uses_elsewhere(document, uses);
        if elsewhere.is_empty() {
            ui.label(
                RichText::new(format!("Delete {id}?"))
                    .size(14.0)
                    .color(TEXT),
            );
            ui.label(
                    RichText::new(if document.ends_with("/asset.json") {
                        "Nothing uses it. Its folder and files go on the next save; undo brings them back until then."
                    } else {
                        "Nothing uses it. Its file goes on the next save; undo brings it back."
                    })
                        .color(MUTED),
                );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let delete = egui::Button::new(RichText::new("Delete").color(TEXT))
                    .fill(egui::Color32::from_rgb(0x99, 0x1b, 0x1b))
                    .stroke(Stroke::NONE);
                if ui.add(delete).clicked() {
                    outcome = match crate::ops::delete(document, id, uses, editor_of(document)) {
                        Ok(edit) => Outcome::Run(edit),
                        Err(error) => Outcome::Fail(error),
                    };
                }
                if ui.button("Cancel").clicked() {
                    outcome = Outcome::Close;
                }
            });
        } else {
            ui.label(
                RichText::new(format!("{id} is still used"))
                    .size(14.0)
                    .color(TEXT),
            );
            ui.label(
                RichText::new("Remove these uses first; then it can be deleted.").color(MUTED),
            );
            ui.add_space(6.0);
            for u in elsewhere.iter().take(12) {
                let text = format!("{} · {}", u.document, u.pointer);
                let label =
                    egui::Label::new(RichText::new(text).monospace().color(SOFT).size(11.0))
                        .truncate()
                        .sense(Sense::click());
                if ui
                    .add(label)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    outcome = Outcome::Reveal(u.document.clone());
                }
            }
            if elsewhere.len() > 12 {
                ui.label(RichText::new(format!("and {} more", elsewhere.len() - 12)).color(FAINT));
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    outcome = Outcome::Close;
                }
            });
        }
        outcome
    }
}

impl Import {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Outcome {
        let Import {
            source,
            id,
            name,
            kind,
            folder,
        } = self;
        let Cx { ids, .. } = cx;
        let mut outcome = Outcome::Open;
        ui.label(RichText::new("Import art").size(14.0).color(TEXT));
        ui.label(
                RichText::new("A glTF binary (.glb) becomes a model, a PNG an icon or texture, in a new folder under assets/. It is written at once; cook to see it in the viewport.")
                    .color(MUTED)
                    .size(11.0),
            );
        ui.add_space(6.0);
        ui.label(RichText::new("File").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(source)
                .font(egui::TextStyle::Monospace)
                .hint_text("/path/to/model.glb")
                .desired_width(f32::INFINITY),
        );
        let path = std::path::PathBuf::from(source.trim());
        let kinds = crate::assets::kinds_for(&path);
        if !kinds.contains(&kind.as_str())
            && let Some(first) = kinds.first()
        {
            *kind = first.to_string();
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .replace([' ', '_'], "-");
        // The id and folder follow the file (once it is one the importer takes)
        // until either is typed in.
        let automatic = id.is_empty()
            || id
                .strip_prefix("asset.")
                .and_then(|rest| rest.split_once('.'))
                .is_some_and(|(group, name)| *folder == format!("{group}/{name}"));
        if automatic && !stem.is_empty() && !kinds.is_empty() && path.is_file() {
            let group = if kinds.first() == Some(&"icon") {
                "icons"
            } else {
                "models"
            };
            *id = format!("asset.{group}.{stem}");
            *folder = format!("{group}/{stem}");
        }
        ui.label(RichText::new("Id").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(id)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        ui.label(RichText::new("Name").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(name)
                .hint_text(stem.replace('-', " "))
                .desired_width(f32::INFINITY),
        );
        ui.label(
            RichText::new("Folder below assets/")
                .color(MUTED)
                .size(11.0),
        );
        ui.add(
            TextEdit::singleline(folder)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        if !kinds.is_empty() {
            egui::ComboBox::from_label("Kind")
                .selected_text(kind.as_str())
                .show_ui(ui, |ui| {
                    for k in kinds {
                        ui.selectable_value(kind, k.to_string(), *k);
                    }
                });
        }
        let problem = if kinds.is_empty() {
            Some("Choose a .glb or .png file.".to_string())
        } else if !path.is_file() {
            Some("No such file.".to_string())
        } else if ids.binary_search(id).is_ok() {
            Some("Another element has this id.".into())
        } else {
            None
        };
        if let Some(problem) = &problem {
            ui.label(RichText::new(problem).color(FAINT).size(11.0));
        }
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(problem.is_none(), primary("Import"))
                .clicked()
            {
                outcome = Outcome::Import(crate::assets::Import {
                    source: path.clone(),
                    id: id.trim().to_string(),
                    name: name.clone(),
                    kind: kind.clone(),
                    folder: folder.trim().to_string(),
                });
            }
            if ui.button("Cancel").clicked() {
                outcome = Outcome::Close;
            }
        });
        outcome
    }
}

impl ImportStarcraft {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Outcome {
        let ImportStarcraft {
            source,
            found,
            id,
            folder,
        } = self;
        let Cx { store, .. } = cx;
        let mut outcome = Outcome::Open;
        ui.label(
            RichText::new("Import a StarCraft II map")
                .size(14.0)
                .color(TEXT),
        );
        ui.label(
                RichText::new("A melee map becomes a block map: its cliff levels, ramps and chasms (as deep water), its playable area with a forest border, its starts, bases for its starts and mineral fields and substance deposits for its geysers. Rocks, towers and decoration are left out. One of its cells is two here.")
                    .color(MUTED)
                    .size(11.0),
            );
        ui.add_space(6.0);
        let maps = match found.maps() {
            Some(maps) => maps,
            None => {
                ui.label(
                    RichText::new("Looking for maps on this machine…")
                        .color(FAINT)
                        .size(11.0),
                );
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(200));
                &[]
            }
        };
        if !maps.is_empty() {
            ui.label(
                RichText::new(format!("On this machine ({})", maps.len()))
                    .color(MUTED)
                    .size(11.0),
            );
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    for map in maps.iter() {
                        let path = map.file.to_string_lossy().into_owned();
                        let on = *source == path;
                        if ui
                            .selectable_label(
                                on,
                                format!("{}  ·  {} players", map.name, map.players),
                            )
                            .clicked()
                        {
                            *source = path;
                            // "Oxide LE" → "oxide".
                            let name = map.name.trim_end_matches(" LE");
                            *id = name
                                .to_lowercase()
                                .split(|c: char| !c.is_ascii_alphanumeric())
                                .filter(|w| !w.is_empty())
                                .collect::<Vec<_>>()
                                .join("-");
                        }
                    }
                });
            ui.add_space(6.0);
        }
        ui.label(RichText::new("File").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(source)
                .font(egui::TextStyle::Monospace)
                .hint_text("/path/to/Map.SC2Map")
                .desired_width(f32::INFINITY),
        );
        let path = std::path::PathBuf::from(source.trim());
        ui.label(RichText::new("Id").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(id)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        ui.label(RichText::new("Folder under maps/").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(folder)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        let problem = if !path.is_file() {
            Some("Choose a StarCraft II map.".to_string())
        } else if let Err(e) = canopy_content::Id::new(id.as_str()) {
            Some(e)
        } else if exists(
            store,
            &format!("maps/{}/{id}.utcm/map.json", folder.trim_matches('/')),
        ) {
            Some("A map with this id is there already.".into())
        } else {
            None
        };
        if let Some(problem) = &problem {
            ui.label(RichText::new(problem).color(FAINT).size(11.0));
        }
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(problem.is_none(), primary("Import"))
                .clicked()
            {
                outcome = Outcome::Starcraft(
                    source.trim().to_string(),
                    id.clone(),
                    folder.trim_matches('/').to_string(),
                );
            }
            if ui.button("Cancel").clicked() {
                outcome = Outcome::Close;
            }
        });
        outcome
    }
}

impl NewCampaign {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Outcome {
        let NewCampaign {
            id,
            name,
            race,
            races,
        } = self;
        let Cx {
            store,
            base_version,
            ..
        } = cx;
        let mut outcome = Outcome::Open;
        let root = format!("{}/{id}.utcc", crate::campaign::DIR);
        let taken = exists(store, &crate::campaign::document(&root));
        match campaigns::new_campaign_dialog(ui, id, name, race, races, taken, base_version) {
            campaigns::Answer::Run(edit) => outcome = Outcome::Run(edit),
            campaigns::Answer::Close => outcome = Outcome::Close,
            campaigns::Answer::Open => {}
        }
        outcome
    }
}

impl NewMap {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Outcome {
        let NewMap {
            group,
            id,
            name,
            size,
            biome,
            biomes,
        } = self;
        let Cx {
            store,
            content,
            base_version,
            ..
        } = cx;
        let mut outcome = Outcome::Open;
        ui.label(RichText::new("New map").size(14.0).color(TEXT));
        ui.add_space(6.0);
        ui.label(RichText::new("Id").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(id)
                .font(egui::TextStyle::Monospace)
                .hint_text("amber-falls")
                .desired_width(f32::INFINITY),
        );
        ui.label(RichText::new("Name").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(name)
                .hint_text("Amber Falls")
                .desired_width(f32::INFINITY),
        );
        ui.label(RichText::new("Folder").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(group)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            egui::ComboBox::from_label("Size")
                .selected_text(format!("{size} cells"))
                .show_ui(ui, |ui| {
                    for s in [192, 256, 320, 384, 512, 640, 768, 1024, 1536, 2048] {
                        ui.selectable_value(size, s, format!("{s} cells"));
                    }
                });
            egui::ComboBox::from_label("Biome")
                .selected_text(biome.as_str())
                .show_ui(ui, |ui| {
                    for b in biomes.iter() {
                        ui.selectable_value(biome, b.clone(), b.as_str());
                    }
                });
        });
        let root = format!("maps/{}/{id}.utcm", group.trim_matches('/'));
        let problem = if id.is_empty() {
            Some("Type its id.".to_string())
        } else if let Err(e) = canopy_content::Id::new(id.as_str()) {
            Some(e)
        } else if id.contains('.') {
            Some("A map id has no dots.".into())
        } else if group.trim_matches('/').is_empty() {
            Some("Type its folder.".into())
        } else if exists(store, &format!("{root}/map.json")) {
            Some(format!("{root} already exists."))
        } else if content.is_none() {
            Some("Waiting for the package to pass its check.".into())
        } else {
            None
        };
        ui.label(
                RichText::new(problem.clone().unwrap_or_else(|| format!("Creates {root}, flat, with two main bases in opposite corners: move them and add camps with the map tools.")))
                    .color(FAINT)
                    .size(11.0),
            );
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(problem.is_none(), primary("Create"))
                .clicked()
            {
                let title = if name.trim().is_empty() {
                    id.clone()
                } else {
                    name.trim().to_string()
                };
                if let Some(content) = &content {
                    match crate::map::new_map(
                        content,
                        base_version,
                        group.trim_matches('/'),
                        id,
                        &title,
                        *size,
                        biome,
                    ) {
                        Ok(commands) => {
                            outcome = Outcome::Run(Edit {
                                label: format!("Create map {id}"),
                                context: Context {
                                    editor: Kind::Maps,
                                    document: format!("{root}/map.json"),
                                    pointer: None,
                                },
                                commands,
                                merge: None,
                            });
                        }
                        Err(e) => outcome = Outcome::Fail(e),
                    }
                }
            }
            if ui.button("Cancel").clicked() {
                outcome = Outcome::Close;
            }
        });
        outcome
    }
}

impl Create {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> Outcome {
        let Create {
            kind,
            section,
            folder,
            id,
        } = self;
        let Cx { store, ids, .. } = cx;
        let mut outcome = Outcome::Open;
        ui.label(
            RichText::new(format!("New in {}", kind.name()))
                .size(14.0)
                .color(TEXT),
        );
        ui.add_space(6.0);
        let files: Vec<usize> = kind
            .sections()
            .iter()
            .enumerate()
            .filter(|(_, (_, c))| c.form == Storage::Files)
            .map(|(i, _)| i)
            .collect();
        if files.len() > 1 {
            egui::ComboBox::from_label("Collection")
                .selected_text(kind.sections()[*section].0)
                .show_ui(ui, |ui| {
                    for i in &files {
                        ui.selectable_value(section, *i, kind.sections()[*i].0);
                    }
                });
        }
        ui.label(RichText::new("Id").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(id)
                .font(egui::TextStyle::Monospace)
                .hint_text("kind.group.name")
                .desired_width(f32::INFINITY),
        );
        ui.label(RichText::new("Folder").color(MUTED).size(11.0));
        ui.add(
            TextEdit::singleline(folder)
                .font(egui::TextStyle::Monospace)
                .desired_width(f32::INFINITY),
        );
        let dir = kind.sections()[*section].1.dir;
        let tail = id.rsplit('.').next().unwrap_or_default();
        let folder_part = folder.trim_matches('/');
        let path = if folder_part.is_empty() {
            format!("{dir}/{tail}.json")
        } else {
            format!("{dir}/{folder_part}/{tail}.json")
        };
        let problem = if id.is_empty() {
            Some("Type its id.".to_string())
        } else if let Err(e) = canopy_content::Id::new(id.as_str()) {
            Some(e)
        } else if ids.binary_search(id).is_ok() {
            Some("Another element has this id.".into())
        } else if exists(store, &path) {
            Some(format!("{path} already exists."))
        } else {
            None
        };
        ui.label(
            RichText::new(problem.clone().unwrap_or_else(|| format!("Creates {path}")))
                .color(FAINT)
                .size(11.0),
        );
        ui.add_space(12.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(problem.is_none(), primary("Create"))
                .clicked()
            {
                let schema = canopy_content::schema::of_document(&path);
                let mut value = match &schema {
                    Some(schema) => Form::new(Some(schema), &path, &[]).default_of(schema),
                    None => Value::Object(Default::default()),
                };
                let mut commands = Vec::new();
                if let Value::Object(object) = &mut value {
                    object.shift_insert(0, "id".into(), Value::String(id.clone()));
                    // A named element's name goes to its package's text library
                    // (D96); other documents keep a `name` of their own.
                    object.shift_remove("description");
                    let text = crate::text::key(&path, &Value::Object(object.clone()))
                        .zip(crate::text::file(&path));
                    if let Some((key, file)) = text {
                        object.shift_remove("name");
                        let entry = format!("{key}.name");
                        let name = Value::String(tail.to_string());
                        commands.push(match store.as_mut().map(|s| s.get(&file)) {
                            Some(Ok(Some(_))) => Command::Set {
                                document: file,
                                pointer: crate::text::pointer(&entry),
                                value: name,
                                at: None,
                            },
                            _ => Command::Create {
                                document: file,
                                value: serde_json::json!({ entry: name }),
                            },
                        });
                    } else {
                        let named = schema
                            .as_ref()
                            .and_then(|s| s.pointer("/properties/name"))
                            .is_some();
                        if named && !object.contains_key("name") {
                            object.shift_insert(1, "name".into(), Value::String(tail.to_string()));
                        }
                    }
                }
                outcome = Outcome::Run(Edit {
                    label: format!("Create {id}"),
                    context: Context {
                        editor: *kind,
                        document: path.clone(),
                        pointer: None,
                    },
                    commands: std::iter::once(Command::Create {
                        document: path,
                        value,
                    })
                    .chain(commands)
                    .collect(),
                    merge: None,
                });
            }
            if ui.button("Cancel").clicked() {
                outcome = Outcome::Close;
            }
        });
        outcome
    }
}
