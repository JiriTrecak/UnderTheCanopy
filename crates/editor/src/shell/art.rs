//! The shell's side of the asset editor (docs/editor.md, M4): importing art and cooking
//! the pack from the editor.

use super::*;

impl Shell {
    /// Copies art in as a new asset folder; the libraries read it at once.
    pub(super) fn import_asset(
        &mut self,
        request: &crate::assets::Import,
    ) -> Result<String, String> {
        let root = self.package.as_ref().map_err(Clone::clone)?.root.clone();
        let document = crate::assets::import(&root, request)?;
        // The folder appeared on disk: read the libraries again.
        self.structure = None;
        self.reread = None;
        if let Ok(package) = self.package.clone() {
            self.refresh_libraries(&package);
        }
        self.checked = None;
        Ok(document)
    }

    /// Reads the pictures of the open document when it is a ground texture
    /// (`terrain-material`) and they are not read yet.
    pub(super) fn load_ground_picture(&mut self, ctx: &egui::Context, active: Option<&str>) {
        let Some(document) = active.filter(|d| DocKind::of(d) == DocKind::Asset) else {
            return;
        };
        if self
            .ground_picture
            .as_ref()
            .is_some_and(|(d, _)| d == document)
        {
            return;
        }
        let ground = self
            .store
            .as_mut()
            .and_then(|s| s.get(document).ok().flatten())
            .is_some_and(|v| v.get("kind").and_then(Value::as_str) == Some("terrain-material"));
        if !ground {
            return;
        }
        let Ok(package) = &self.package else {
            return;
        };
        let picture = crate::ground::picture::load(ctx, &package.root, document);
        self.ground_picture = Some((document.to_string(), picture));
    }

    /// Asks for a Poly Haven zip and imports it on a thread (`ground::polyhaven`): checked
    /// strictly, packed at the ground tiles' size and written as a ground texture pair.
    pub(super) fn start_polyhaven(&mut self) {
        if let Some((zip, _)) = &self.polyhaven {
            self.say(format!("Still importing {zip}."), true);
            return;
        }
        let root = match &self.package {
            Ok(package) => package.root.clone(),
            Err(error) => {
                self.say(error.clone(), true);
                return;
            }
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import Poly Haven ground texture")
            .add_filter("Poly Haven zip", &["zip"])
            .pick_file()
        else {
            return;
        };
        let zip = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let (send, receive) = std::sync::mpsc::channel();
        let size = crate::ground::outside::Target::default().size;
        let spawned = std::thread::Builder::new()
            .name("editor-polyhaven".into())
            .spawn(move || {
                let result = crate::ground::polyhaven::read(&path).and_then(|set| {
                    crate::ground::polyhaven::import(&set, &root.join("assets"), size)
                });
                let _ = send.send(result);
            });
        match spawned {
            Ok(_) => {
                self.say(format!("Importing {zip}…"), false);
                self.polyhaven = Some((zip, receive));
            }
            Err(error) => self.say(format!("cannot start the import: {error}"), true),
        }
    }

    /// Takes a finished Poly Haven import: the libraries read the new texture, it opens in
    /// the Assets workbench with its picture, and the pack cooks it for the maps.
    pub(super) fn polyhaven_done(&mut self, ctx: &egui::Context) {
        let Some((zip, receive)) = &self.polyhaven else {
            return;
        };
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(format!("the import of {zip} stopped"))
            }
        };
        let zip = zip.clone();
        self.polyhaven = None;
        match result {
            Ok(imported) => {
                self.structure = None;
                self.reread = None;
                if let Ok(package) = self.package.clone() {
                    self.refresh_libraries(&package);
                }
                self.checked = None;
                self.say(
                    format!(
                        "Imported {} as {}; cooking it into the pack.",
                        imported.title, imported.albedo
                    ),
                    false,
                );
                self.reveal_document(&imported.document);
                self.start_cook();
            }
            Err(error) => self.say(format!("{zip}: {error}"), true),
        }
    }

    /// Imports a StarCraft II map (`starcraft::import`); the libraries read it at once.
    pub(super) fn import_starcraft(
        &mut self,
        source: &str,
        id: &str,
        folder: &str,
    ) -> Result<crate::starcraft::Report, String> {
        let root = self.package.as_ref().map_err(Clone::clone)?.root.clone();
        let data = self.data.clone().ok_or("the editor has no data folder")?;
        let content = self
            .checker
            .as_ref()
            .and_then(|c| c.content().cloned())
            .ok_or("the package has not passed a check yet")?;
        let report = crate::starcraft::import(
            std::path::Path::new(source),
            id,
            folder,
            &root,
            &data,
            &content,
        )?;
        self.structure = None;
        self.reread = None;
        if let Ok(package) = self.package.clone() {
            self.refresh_libraries(&package);
        }
        self.checked = None;
        Ok(report)
    }

    /// Plays the preview's clip `index` (captures).
    pub fn play_clip(&mut self, index: usize) {
        self.clip = Some(index);
    }

    /// Starts cooking the changed assets into the pack on a thread, with the cooker's
    /// library (as `just cook` does), unless a cook is running.
    pub(super) fn start_cook(&mut self) {
        if self.cooking.is_some() {
            return;
        }
        let Some(data) = self.data.clone() else {
            self.say("The editor has no data folder to cook.".into(), true);
            return;
        };
        self.say("Cooking the changed assets…".into(), false);
        self.cooking = Some(std::thread::spawn(move || {
            let _span = tracing::info_span!("editor_cook").entered();
            let options = canopy_cook::Options {
                out: data.join("target/cooked"),
                data,
                force: false,
                allow_lfs_pointers: false,
                release: false,
                effect_budget: None,
            };
            let report =
                canopy_cook::cook(&options).map_err(|e| format!("The cook failed: {e:#}"))?;
            if report.errors() > 0 {
                let errors: Vec<String> = report
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == canopy_cook::diag::Severity::Error)
                    .take(6)
                    .map(ToString::to_string)
                    .collect();
                return Err(format!(
                    "The cook failed: {} errors in the inputs; the pack was not written: {}",
                    report.errors(),
                    errors.join("\n")
                ));
            }
            Ok(if report.up_to_date {
                "the pack is up to date".to_string()
            } else {
                format!(
                    "{} of {} jobs cooked, {} entries",
                    report.cooked, report.jobs, report.entries
                )
            })
        }));
    }

    /// Takes in a finished cook: the viewports and map scenes open the new pack.
    pub(super) fn poll_cook(&mut self) {
        if !self.cooking.as_ref().is_some_and(|c| c.is_finished()) {
            return;
        }
        let result = self
            .cooking
            .take()
            .expect("a cook")
            .join()
            .unwrap_or_else(|_| Err("the cook panicked".into()));
        match &result {
            Ok(summary) => {
                self.reload_pack = true;
                self.resources = None;
                self.clips = None;
                for session in self.maps.values_mut() {
                    session.scene = None;
                }
                self.say(format!("Cooked: {summary}"), false);
            }
            Err(error) => self.say(error.clone(), true),
        }
        let answer = result.map(|summary| serde_json::json!({ "cooked": summary }));
        for reply in self.cook_waiting.drain(..) {
            let _ = reply.send(answer.clone());
        }
    }
}
