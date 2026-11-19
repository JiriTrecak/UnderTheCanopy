//! What the shell asks before acting on unsaved edits (D175): Test in game while the
//! open map has some (Save, Don't save, Cancel), and closing a tab whose document has
//! some, by its × or Cmd+W (the same three). And the map the Maps editor had open last,
//! remembered in the user folder and opened again when the editor shows Maps with none;
//! and the editor shown last, which the next start opens (Maps when none is remembered).

use super::*;

/// The editor's own state in the user folder (never in the repository).
const STATE: &str = "editor/state.json";

/// A Save, Don't save, Cancel prompt's answer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Answer {
    Save,
    DontSave,
    Cancel,
}

/// The editor's state file in the user folder, or an empty object.
fn read_state(user: &std::path::Path) -> Value {
    std::fs::read_to_string(user.join(STATE))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}))
}

/// The map document the Maps editor had open last (`maps/<group>/<id>.utcm/map.json`).
pub(super) fn last_map(user: Option<&std::path::Path>) -> Option<String> {
    read_state(user?)["lastMap"].as_str().map(str::to_string)
}

/// The editor (rail entry) shown last, Maps when none is remembered.
pub(super) fn last_editor(user: Option<&std::path::Path>) -> Kind {
    user.map(read_state)
        .and_then(|state| {
            let label = state["lastEditor"].as_str()?.to_string();
            crate::library::KINDS
                .into_iter()
                .find(|k| k.label() == label)
        })
        .unwrap_or(Kind::Maps)
}

/// Writes `key` into the editor's state file in the user folder.
fn write_state(user: &std::path::Path, key: &str, value: Value) {
    let mut state = read_state(user);
    state[key] = value;
    let file = user.join(STATE);
    if let Some(folder) = file.parent()
        && std::fs::create_dir_all(folder).is_ok()
    {
        let _ = std::fs::write(file, crate::document::format(&state));
    }
}

/// Whether `path` is one of `document`'s own files: a map's or a campaign's whole
/// package folder, else the document itself (as the tab's unsaved mark counts them).
fn own_file(document: &str, path: &str) -> bool {
    match crate::map::root_of(document).or_else(|| crate::campaign::root_of(document)) {
        Some(root) => path.starts_with(&format!("{root}/")),
        None => path == document,
    }
}

/// A modal asking about unsaved edits: Save, Don't save, Cancel (Esc and the backdrop
/// cancel). `None` while it waits.
fn ask(ctx: &egui::Context, id: &str, title: &str, body: &str) -> Option<Answer> {
    let mut answer = None;
    let response = egui::Modal::new(Id::new(id))
        .backdrop_color(egui::Color32::from_black_alpha(150))
        .frame(
            Frame::new()
                .fill(RAISED)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(10)
                .inner_margin(Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(RichText::new(title).size(14.0).color(TEXT));
            ui.add_space(4.0);
            ui.label(RichText::new(body).color(MUTED));
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(primary("Save")).clicked() {
                    answer = Some(Answer::Save);
                }
                if ui.button("Don't save").clicked() {
                    answer = Some(Answer::DontSave);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(Answer::Cancel);
                }
            });
        });
    if response.should_close() && answer.is_none() {
        answer = Some(Answer::Cancel);
    }
    answer
}

impl Shell {
    /// Remembers the map the Maps editor shows, and opens the remembered one the first
    /// time the editor shows Maps with no map open. Each frame, after the libraries.
    pub(super) fn follow_last_map(&mut self) {
        if self.current != Kind::Maps {
            return;
        }
        let open = self
            .workspaces
            .get(&Kind::Maps)
            .is_some_and(|w| w.dock.iter_all_tabs().next().is_some());
        if !std::mem::replace(&mut self.map_restored, true)
            && !open
            && let Some(document) = self.last_map.clone()
            && self
                .store
                .as_mut()
                .is_some_and(|s| matches!(s.get(&document), Ok(Some(_))))
        {
            self.reveal_document(&document);
            return;
        }
        let Some(document) = self
            .active_document()
            .filter(|d| crate::map::root_of(d).is_some())
        else {
            return;
        };
        if self.last_map.as_deref() == Some(document.as_str()) {
            return;
        }
        self.last_map = Some(document.clone());
        let Some(user) = &self.user else { return };
        write_state(user, "lastMap", Value::String(document));
    }

    /// Remembers the editor shown, so the next start opens it again. Each frame.
    pub(super) fn follow_last_editor(&mut self) {
        if self.last_editor == self.current {
            return;
        }
        self.last_editor = self.current;
        let Some(user) = &self.user else { return };
        write_state(
            user,
            "lastEditor",
            Value::String(self.current.label().to_string()),
        );
    }

    /// The map the Maps editor shows, when it has unsaved edits.
    fn unsaved_open_map(&mut self) -> Option<String> {
        if self.current != Kind::Maps {
            return None;
        }
        let document = self.active_document()?;
        crate::map::root_of(&document)?;
        let store = self.store.as_ref()?;
        tabs::unsaved(store, &document).then_some(document)
    }

    /// Test in game (or with AI): asks first while the open map has unsaved edits.
    pub(super) fn ask_test(&mut self, autoplay: bool) {
        if self.unsaved_open_map().is_some() {
            self.test_ask = Some(autoplay);
        } else {
            self.start_test(autoplay);
        }
    }

    /// Plays the checked content, on the open map (its unsaved edits included) when the
    /// Maps editor shows one.
    pub(super) fn start_test(&mut self, autoplay: bool) {
        let Some(content) = self.testable() else {
            return;
        };
        let open = (self.current == Kind::Maps)
            .then(|| self.active_document())
            .flatten()
            .and_then(|d| self.workspaces.get(&Kind::Maps).map(|w| w.element(&d)));
        let map_package = match &open {
            Some(element) => match self.unsaved_map(&element.path, &element.id) {
                Ok(path) => path,
                Err(error) => {
                    self.say(
                        format!("The map's edits could not be copied: {error}"),
                        true,
                    );
                    return;
                }
            },
            None => None,
        };
        self.test = Some(crate::Test {
            content,
            map: open.map(|e| e.id),
            map_package,
            encounter: None,
            campaign: None,
            autoplay,
        });
    }

    /// Writes `document`'s own files; whether nothing is left unsaved of them.
    fn save_own(&mut self, document: &str) -> bool {
        let Some(store) = &mut self.store else {
            return false;
        };
        match store.save_where(|p| own_file(document, p)) {
            Ok(written) => {
                if !written.is_empty() {
                    let text = match written.as_slice() {
                        [one] => format!("Saved {one}"),
                        many => format!("Saved {} files", many.len()),
                    };
                    self.say(text, false);
                }
                true
            }
            Err(error) => {
                self.say(format!("Not saved: {error}"), true);
                false
            }
        }
    }

    /// Asks whether to save the open map before Test in game.
    pub(super) fn test_dialog(&mut self, ctx: &egui::Context) {
        let Some(autoplay) = self.test_ask else {
            return;
        };
        let answer = ask(
            ctx,
            "test-unsaved",
            "Save the map first?",
            "The map has unsaved changes. Save them before testing?",
        );
        let Some(answer) = answer else { return };
        self.test_ask = None;
        match answer {
            Answer::Save => {
                if let Some(document) = self.unsaved_open_map()
                    && !self.save_own(&document)
                {
                    return;
                }
                self.start_test(autoplay);
            }
            Answer::DontSave => self.start_test(autoplay),
            Answer::Cancel => {}
        }
    }

    /// Closes the current editor's focused tab (Cmd+W), asking first when its document
    /// has unsaved edits.
    pub(super) fn close_focused_tab(&mut self) {
        let kind = self.current;
        if let Some(document) = self.active_document() {
            self.request_close(kind, &document);
        }
    }

    /// Closes `document`'s tab in `kind`'s editor, or asks first when it has unsaved
    /// edits (the tab's × asks the same).
    pub(super) fn request_close(&mut self, kind: Kind, document: &str) {
        let unsaved = self
            .store
            .as_ref()
            .is_some_and(|s| tabs::unsaved(s, document));
        if unsaved {
            self.closing = Some((kind, document.to_string()));
        } else {
            self.close_tab(kind, document);
        }
    }

    fn close_tab(&mut self, kind: Kind, document: &str) {
        let Some(workspace) = self.workspaces.get_mut(&kind) else {
            return;
        };
        if let Some(path) = workspace.dock.find_tab_from(|d| d.document == document) {
            workspace.dock.remove_tab(path);
        }
        // The one in front now: the last tab left, or the editor shows no document.
        if let Some(path) = workspace.dock.iter_all_tabs().last().map(|(p, _)| p) {
            let _ = workspace.dock.set_active_tab(path);
            workspace
                .dock
                .set_focused_node_and_surface(path.node_path());
        }
    }

    /// Asks whether to save a tab's document before it closes.
    pub(super) fn close_dialog(&mut self, ctx: &egui::Context) {
        let Some((kind, document)) = self.closing.clone() else {
            return;
        };
        let name = self
            .workspaces
            .get(&kind)
            .and_then(|w| {
                w.dock
                    .iter_all_tabs()
                    .find(|(_, d)| d.document == document)
                    .map(|(_, d)| d.name.clone())
            })
            .unwrap_or_else(|| "This document".into());
        let answer = ask(
            ctx,
            "close-unsaved",
            &format!("Save {name}?"),
            "It has unsaved changes. Closing without saving gives them up.",
        );
        let Some(answer) = answer else { return };
        self.closing = None;
        match answer {
            Answer::Save => {
                if self.save_own(&document) {
                    self.close_tab(kind, &document);
                }
            }
            Answer::DontSave => {
                if let Some(store) = &mut self.store {
                    store.discard_where(|p| own_file(&document, p));
                }
                self.close_tab(kind, &document);
            }
            Answer::Cancel => {}
        }
    }
}
