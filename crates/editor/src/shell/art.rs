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
        let Some(document) =
            active.filter(|d| d.starts_with("assets/") && d.ends_with("/asset.json"))
        else {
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

    /// Starts cooking the changed assets into the pack (`canopy-cook`, as `just cook`
    /// does), unless a cook is running.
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
            let output = std::process::Command::new("cargo")
                .args(["run", "-q", "-p", "canopy-cook", "--", "--data"])
                .arg(&data)
                .arg("--out")
                .arg(data.join("target/cooked"))
                .current_dir(&data)
                .output()
                .map_err(|e| format!("cannot run the cooker: {e}"))?;
            let text = format!(
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if output.status.success() {
                // The cooker's summary line ("cook: 3 of 364 jobs cooked, …").
                Ok(text
                    .lines()
                    .rev()
                    .find(|l| l.starts_with("cook:"))
                    .map_or("the pack is up to date", |l| {
                        l.trim_start_matches("cook:").trim()
                    })
                    .to_string())
            } else {
                let error = String::from_utf8_lossy(&output.stderr);
                let last: Vec<&str> = error.lines().rev().take(6).collect();
                Err(format!(
                    "The cook failed: {}",
                    last.into_iter().rev().collect::<Vec<_>>().join("\n")
                ))
            }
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
