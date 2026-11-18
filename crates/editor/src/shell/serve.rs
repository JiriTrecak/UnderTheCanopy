//! The shell's side of MCP (docs/editor.md): answering tool calls with the editor's own
//! state and commands, starting and stopping the server, its token and its setting.

use super::*;
use crate::mcp::{self, Call, Tool};

/// The editor's settings file in the user folder.
const SETTINGS: &str = "editor.json";
/// The per-install token MCP clients must send.
const TOKEN: &str = "editor-mcp-token";

/// A token from the operating system's randomness (std's hasher keys are seeded from it).
fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2)
        .map(|_| {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u64(std::process::id().into());
            format!("{:016x}", hasher.finish())
        })
        .collect()
}

/// The install's token, made on first use.
pub(super) fn token(user: Option<&std::path::Path>) -> String {
    let Some(user) = user else {
        return new_token();
    };
    let file = user.join(TOKEN);
    if let Ok(text) = std::fs::read_to_string(&file)
        && text.trim().len() >= 16
    {
        return text.trim().to_string();
    }
    let token = new_token();
    if let Err(error) = std::fs::write(&file, &token) {
        tracing::warn!(%error, "editor: cannot keep the MCP token");
    }
    token
}

/// Whether the server starts with the editor (the setting).
pub(super) fn autostart(user: Option<&std::path::Path>) -> bool {
    user.and_then(|u| std::fs::read_to_string(u.join(SETTINGS)).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|v| v.get("mcpAutostart").and_then(Value::as_bool))
        .unwrap_or(false)
}

fn store_autostart(user: Option<&std::path::Path>, on: bool) {
    let Some(user) = user else { return };
    let file = user.join(SETTINGS);
    let mut settings = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    settings["mcpAutostart"] = Value::Bool(on);
    if let Err(error) = std::fs::write(&file, crate::document::format(&settings)) {
        tracing::warn!(%error, "editor: cannot keep its settings");
    }
}

impl Shell {
    /// The port of the running server.
    pub fn mcp_port(&self) -> Option<u16> {
        self.server.as_ref().map(|s| s.port)
    }

    pub fn start_mcp(&mut self) {
        if self.server.is_some() || self.store.is_none() {
            return;
        }
        match mcp::start(mcp::port(), self.token.clone(), self.calls.0.clone()) {
            Ok(server) => {
                self.server = Some(server);
                self.mcp_error = None;
            }
            Err(error) => {
                tracing::warn!(%error, "editor: MCP server");
                self.mcp_error = Some(format!("Port {} is taken: {error}", mcp::port()));
            }
        }
    }

    pub fn stop_mcp(&mut self) {
        self.server = None;
    }

    /// The command that adds the server to Claude Code.
    pub fn claude_command(&self) -> String {
        mcp::claude_command(mcp::port(), &self.token)
    }

    /// What the editor does each frame besides drawing: finished checks, files changed on
    /// disk, libraries, the next check and MCP's calls. A headless editor runs only this.
    pub fn tick(&mut self) {
        if let Some(checker) = &mut self.checker {
            checker.poll();
        }
        self.poll_cook();
        self.follow_disk();
        if let Ok(package) = self.package.clone() {
            self.refresh_libraries(&package);
        }
        self.check();
        self.serve_calls();
    }

    /// Runs MCP's tool `name` with `args` at once, as an agent's call would (captures and
    /// tests; tools that wait for a check, a cook or a thread are not offered here).
    pub fn run_tool(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let tool = mcp::parse(name, args)?;
        if matches!(
            tool,
            Tool::Problems
                | Tool::Encounter(_)
                | Tool::Sound(_)
                | Tool::Cook
                | Tool::LabRun(_)
                | Tool::Image(crate::images::Call::Generate(_))
        ) {
            return Err(format!("{name} answers later; it cannot run at once"));
        }
        self.answer(tool)
    }

    /// Answers the tool calls that arrived; `problems` waits for the current check.
    pub fn serve_calls(&mut self) {
        let mut arrived: Vec<Call> = std::mem::take(&mut self.queued_calls)
            .into_iter()
            .chain(self.calls.1.try_iter())
            .collect();
        // Until the package's first check lands nothing has its content to answer from
        // (a headless server just started): the calls wait for it, as `problems` does.
        if self.first_check_pending() {
            self.queued_calls = std::mem::take(&mut arrived);
        }
        for Call { tool, reply } in arrived {
            if matches!(tool, Tool::Problems) {
                self.waiting.push(reply);
                continue;
            }
            if let Tool::Encounter(args) = tool {
                self.encounter_waiting.push((args, reply));
                continue;
            }
            if let Tool::Sound(call) = tool {
                match self.data.clone() {
                    Some(data) => {
                        std::thread::spawn(move || {
                            let _ = reply.send(crate::sound::run(&data, call));
                        });
                    }
                    None => {
                        let _ = reply.send(Err("The editor has no data folder.".into()));
                    }
                }
                continue;
            }
            if let Tool::Image(crate::images::Call::Generate(args)) = tool {
                self.start_image(args, reply);
                continue;
            }
            if matches!(tool, Tool::Cook) {
                self.start_cook();
                self.cook_waiting.push(reply);
                continue;
            }
            if let Tool::LabRun(args) = tool {
                // A run can take a second or more: off the editor's thread, on the content
                // and scenario as they are now.
                match self.lab_job(&args) {
                    Ok((content, lab)) => {
                        std::thread::spawn(move || {
                            let _ = reply.send(run_lab(content, &lab, &args));
                        });
                    }
                    Err(error) => {
                        let _ = reply.send(Err(error));
                    }
                }
                continue;
            }
            let answer = self.answer(tool);
            let _ = reply.send(answer);
        }
        self.poll_images();
        if !self.encounter_waiting.is_empty() && !self.checking() {
            let content = self.checked_content();
            for (args, reply) in std::mem::take(&mut self.encounter_waiting) {
                let answer = match &content {
                    Some(content) => crate::encounter::headless(content, &args),
                    None => Err("No version of the package has passed the check yet.".into()),
                };
                let _ = reply.send(answer);
            }
        }
        if !self.waiting.is_empty() && !self.checking() {
            let answer = self.problems_value();
            for reply in self.waiting.drain(..) {
                let _ = reply.send(Ok(answer.clone()));
            }
        }
    }

    /// Whether the package has a checker whose first check has not finished yet.
    fn first_check_pending(&self) -> bool {
        self.store.is_some() && self.checker.as_ref().is_some_and(|c| c.report().is_none())
    }

    fn problems_value(&self) -> Value {
        let problems: Vec<Value> = self
            .checker
            .as_ref()
            .and_then(|c| c.report())
            .map(|r| {
                r.problems
                    .iter()
                    .map(|p| {
                        serde_json::json!({
                            "file": p.file,
                            "document": p.document,
                            "location": p.location,
                            "message": p.message,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        serde_json::json!({ "problems": problems })
    }

    /// Every use of `id` in the package.
    pub(super) fn find_uses(&mut self, id: &str) -> Vec<Use> {
        let mut uses = Vec::new();
        let documents = self.all_documents();
        if let Some(store) = &mut self.store {
            for path in documents {
                if let Ok(Some(value)) = store.get(&path) {
                    references::find(&path, value, id, &mut uses);
                }
            }
        }
        uses
    }

    fn answer(&mut self, tool: Tool) -> Result<Value, String> {
        use serde_json::json;
        if self.store.is_none() {
            return Err("The base package could not be opened.".into());
        }
        if matches!(
            tool,
            Tool::MapCreate(_)
                | Tool::MapInfo { .. }
                | Tool::MapPicture { .. }
                | Tool::MapBlocks(_)
                | Tool::MapRamps(_)
                | Tool::MapOutlines(_)
                | Tool::MapRivers(_)
                | Tool::MapHills(_)
                | Tool::MapShape(_)
                | Tool::MapPaint(_)
                | Tool::MapDetails(_)
                | Tool::MapScatter(_)
                | Tool::MapPatch(_)
                | Tool::MapLights(_)
                | Tool::MapPlace(_)
                | Tool::MapConvertBases(_)
                | Tool::MapRemove(_)
                | Tool::MapAtmosphere(_)
                | Tool::AtmosphereInfo { .. }
                | Tool::MapPreview { .. }
        ) {
            return self.answer_map(tool);
        }
        if let Tool::Campaign(call) = tool {
            return self.answer_campaign(call);
        }
        match tool {
            Tool::Status => {
                let editor = self.current.label().to_lowercase();
                let open = self.active_document();
                let store = self.store.as_ref().expect("checked");
                Ok(json!({
                    "editor": editor,
                    "open": open,
                    "package": self.package.as_ref().map(|p| p.root.display().to_string()).unwrap_or_default(),
                    "unsaved": store.dirty(),
                    "undo": store.undo_label(),
                    "redo": store.redo_label(),
                    "problems": self.problem_count(),
                    "checking": self.checking(),
                }))
            }
            Tool::List { editor } => {
                let wanted = editor.map(|e| e.to_lowercase());
                let mut out = Vec::new();
                for kind in KINDS {
                    if let Some(wanted) = &wanted
                        && kind.label().to_lowercase() != *wanted
                        && kind.name().to_lowercase() != *wanted
                    {
                        continue;
                    }
                    let Some(workspace) = self.workspaces.get(&kind) else {
                        continue;
                    };
                    let mut elements = Vec::new();
                    workspace
                        .library
                        .nodes
                        .iter()
                        .for_each(|n| n.elements(&mut elements));
                    for e in elements {
                        out.push(json!({
                            "editor": kind.label().to_lowercase(),
                            "id": e.id,
                            "name": e.name,
                            "document": e.document,
                        }));
                    }
                }
                if out.is_empty() && wanted.is_some() {
                    let names: Vec<String> =
                        KINDS.iter().map(|k| k.label().to_lowercase()).collect();
                    return Err(format!("No such editor: {}.", names.join(", ")));
                }
                Ok(Value::Array(out))
            }
            Tool::Read { document } => {
                let store = self.store.as_mut().expect("checked");
                let value = store
                    .get(&document)
                    .map_err(|e| e.to_string())?
                    .cloned()
                    .ok_or_else(|| format!("{document}: no such document"))?;
                Ok(json!({
                    "document": document,
                    "unsaved": store.is_dirty(&document),
                    "value": value,
                }))
            }
            Tool::Schema { document } => {
                Ok(canopy_content::schema::of_document(&document).unwrap_or(Value::Null))
            }
            Tool::Edit { label, commands } => {
                let document = commands
                    .first()
                    .map(|c| c.document().to_string())
                    .ok_or("No commands.")?;
                let context = Context {
                    editor: Kind::of_document(&document).unwrap_or(self.current),
                    document,
                    pointer: None,
                };
                let store = self.store.as_mut().expect("checked");
                store
                    .run(&label, context, commands)
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "done": label, "unsaved": store.dirty().len() }))
            }
            Tool::Undo => {
                let label = self
                    .store
                    .as_ref()
                    .and_then(|s| s.undo_label().map(str::to_string));
                self.undo();
                label
                    .map(|l| json!({ "undone": l }))
                    .ok_or("Nothing to undo.".into())
            }
            Tool::Redo => {
                let label = self
                    .store
                    .as_ref()
                    .and_then(|s| s.redo_label().map(str::to_string));
                self.redo();
                label
                    .map(|l| json!({ "redone": l }))
                    .ok_or("Nothing to redo.".into())
            }
            Tool::Save { force } => {
                let problems = self.problem_count().unwrap_or(0);
                if problems > 0 && !force {
                    return Err(format!(
                        "The check finds {problems} problems (see problems); fix them or save with force."
                    ));
                }
                let store = self.store.as_mut().expect("checked");
                let written = store.save().map_err(|e| e.to_string())?;
                Ok(json!({ "written": written }))
            }
            Tool::Problems => Ok(self.problems_value()),
            Tool::UnusedAssets => Ok(json!({ "unused": self.unused_assets() })),
            Tool::SoundEvents => match self.checked_content() {
                Some(content) => Ok(crate::sound::events(&content)),
                None => Err("No version of the package has passed the check yet.".into()),
            },
            Tool::Sound(_) => unreachable!("sound calls answer when they finish"),
            Tool::Image(crate::images::Call::View(args)) => self.view_image(args),
            Tool::Image(crate::images::Call::Generate(_)) => {
                unreachable!("pictures answer when they are painted")
            }
            Tool::Cook => unreachable!("cooks answer when they finish"),
            Tool::ImportStarcraft(args) => match (&args.source, &args.id) {
                (Some(source), Some(id)) => {
                    let report = self.import_starcraft(
                        source,
                        id,
                        args.folder.as_deref().unwrap_or("skirmish"),
                    )?;
                    Ok(serde_json::to_value(report).unwrap_or_default())
                }
                _ => Ok(json!({
                    "maps": crate::starcraft::find()
                        .into_iter()
                        .map(|m| json!({"name": m.name, "players": m.players, "file": m.file}))
                        .collect::<Vec<_>>()
                })),
            },
            Tool::Import(args) => {
                let request = crate::assets::Import {
                    source: args.source.into(),
                    id: args.id,
                    name: args.name.unwrap_or_default(),
                    kind: args.kind,
                    folder: args.folder,
                };
                let document = self.import_asset(&request)?;
                Ok(
                    json!({ "imported": document, "next": "cook, then the asset can be named by definitions and scenery" }),
                )
            }
            Tool::Uses { id } => {
                let uses: Vec<Value> = self
                    .find_uses(&id)
                    .into_iter()
                    .map(|u| json!({ "document": u.document, "pointer": u.pointer, "key": u.key }))
                    .collect();
                Ok(Value::Array(uses))
            }
            Tool::Rename { document, new } => {
                let exists = self
                    .store
                    .as_mut()
                    .is_some_and(|s| matches!(s.get(&document), Ok(Some(_))));
                if !exists {
                    return Err(format!("{document}: no such document"));
                }
                let old = self.id_of(&document);
                if old.is_empty() {
                    return Err(format!("{document}: no element id"));
                }
                canopy_content::Id::new(&new)?;
                if self.ids.binary_search(&new).is_ok() {
                    return Err(format!("{new} is already an element's id."));
                }
                let uses = self.find_uses(&old);
                let store = self.store.as_mut().expect("checked");
                let commands =
                    references::rename(&uses, &new, |d| store.get(d).ok().flatten().cloned());
                let context = Context {
                    editor: Kind::of_document(&document).unwrap_or(self.current),
                    document,
                    pointer: Some("/id".into()),
                };
                store
                    .run(&format!("Rename {old} to {new}"), context, commands)
                    .map_err(|e| e.to_string())?;
                Ok(json!({ "renamed": old, "to": new, "uses": uses.len() }))
            }
            Tool::Open { document } => {
                let exists = self
                    .store
                    .as_mut()
                    .is_some_and(|s| matches!(s.get(&document), Ok(Some(_))));
                if !exists {
                    return Err(format!("{document}: no such document"));
                }
                if Kind::of_document(&document).is_none() {
                    return Err(format!("{document}: no editor shows it"));
                }
                // An outline shows in its campaign's Outline view, at its step.
                if let Some((root, step)) = document
                    .strip_suffix(".json")
                    .and_then(|d| d.rsplit_once("/outlines/"))
                    .filter(|(root, _)| root.ends_with(".utcc"))
                {
                    let campaign = crate::campaign::document(root);
                    let value = self.campaign_value(root)?;
                    let index = crate::campaign::steps(&value)
                        .iter()
                        .position(|s| crate::campaign::text(s, "id") == step);
                    self.select_campaign_step(&campaign, index);
                    self.set_campaign_mode(&campaign, "outline");
                    self.reveal_document(&campaign);
                    return Ok(json!({ "opened": campaign, "view": "outline", "step": step }));
                }
                self.reveal_document(&document);
                Ok(json!({ "opened": document, "editor": self.current.label().to_lowercase() }))
            }
            Tool::Skill { name } => {
                let data = self
                    .data
                    .as_deref()
                    .ok_or("The editor has no repository.")?;
                skill(data, name.as_deref())
            }
            Tool::Doc { path } => {
                let data = self
                    .data
                    .as_deref()
                    .ok_or("The editor has no repository.")?;
                doc(data, &path)
            }
            Tool::LabRun(_) => unreachable!("lab runs answer when they finish"),
            _ => unreachable!("map tools answer above"),
        }
    }

    /// What a lab run needs: the checked content and the scenario as the editor holds it.
    fn lab_job(
        &mut self,
        args: &mcp::LabRunArgs,
    ) -> Result<
        (
            std::sync::Arc<canopy_content::Content>,
            canopy_content::lab::Lab,
        ),
        String,
    > {
        let content = self
            .checked_content()
            .ok_or("No version of the package has passed the check yet.")?;
        let document = if args.scenario.starts_with(crate::lab::PREFIX) {
            args.scenario.clone()
        } else {
            format!(
                "{}{}{}",
                crate::lab::PREFIX,
                args.scenario,
                canopy_content::lab::EXTENSION
            )
        };
        let value = self
            .store
            .as_mut()
            .and_then(|s| s.get(&document).ok().flatten().cloned())
            .ok_or_else(|| {
                format!("No scenario {document}; list_elements with editor lab lists them")
            })?;
        let lab: canopy_content::lab::Lab =
            serde_json::from_value(value).map_err(|e| format!("{document}: {e}"))?;
        let problems = lab.problems(&content);
        if !problems.is_empty() {
            return Err(format!("{document}: {}", problems.join("; ")));
        }
        Ok((content, lab))
    }
}

/// Runs `lab` to its end (or `args.ticks`) and answers its measures.
fn run_lab(
    content: std::sync::Arc<canopy_content::Content>,
    lab: &canopy_content::lab::Lab,
    args: &mcp::LabRunArgs,
) -> Result<Value, String> {
    use canopy_sim::movement::tuning::{Approach, Tuning};
    let mut tuning = Tuning::default();
    if let Some(approach) = &args.approach {
        tuning.approach = match approach.as_str() {
            "spots" => Approach::Spots,
            "direct" => Approach::Direct,
            "ring" => Approach::Ring,
            other => return Err(format!("No approach {other}: spots, direct or ring")),
        };
    }
    if let Some(lead) = args.lead {
        tuning.lead_fleeing = lead;
    }
    let mut run = canopy_sim::lab::Run::tuned(content, lab, tuning).map_err(|e| e.0.to_string())?;
    let end = args.ticks.unwrap_or(lab.duration).min(lab.duration);
    let started = std::time::Instant::now();
    while run.tick() < end {
        run.step();
    }
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(serde_json::json!({
        "scenario": lab.name,
        "seconds": f64::from(run.tick()) / f64::from(canopy_content::lab::TICKS),
        "measures": run.measures(),
        "stepMsMean": ms / f64::from(run.tick().max(1)),
    }))
}

/// The skills folder of the repository at `data`.
fn skills_dir(data: &std::path::Path) -> std::path::PathBuf {
    data.join(".claude").join("skills")
}

/// A skill's `name:` and `description:` from its SKILL.md front matter.
pub(crate) fn skill_summary(text: &str) -> (Option<String>, Option<String>) {
    let mut name = None;
    let mut description = None;
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (None, None);
    }
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(v) = line.strip_prefix("name:") {
            name = Some(v.trim().trim_matches('"').to_string());
        } else if let Some(v) = line.strip_prefix("description:") {
            description = Some(v.trim().trim_matches('"').to_string());
        }
    }
    (name, description)
}

/// The repository's skills (`.claude/skills/*/SKILL.md`), by folder name.
pub(crate) fn skills(data: &std::path::Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(skills_dir(data)) else {
        return out;
    };
    for entry in entries.flatten() {
        let folder = entry.file_name().to_string_lossy().to_string();
        if let Ok(text) = std::fs::read_to_string(entry.path().join("SKILL.md")) {
            let (_, description) = skill_summary(&text);
            out.push((folder, description.unwrap_or_default()));
        }
    }
    out.sort();
    out
}

/// `read_skill`: the list, or one skill's SKILL.md and the names of its other files.
fn skill(data: &std::path::Path, name: Option<&str>) -> Result<Value, String> {
    let Some(name) = name else {
        let list: Vec<Value> = skills(data)
            .into_iter()
            .map(|(name, description)| serde_json::json!({ "name": name, "description": description }))
            .collect();
        return Ok(serde_json::json!({ "skills": list }));
    };
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!("No skill {name}"));
    }
    let folder = skills_dir(data).join(name);
    let text = std::fs::read_to_string(folder.join("SKILL.md"))
        .map_err(|_| format!("No skill {name}; read_skill without a name lists them"))?;
    let mut files: Vec<String> = Vec::new();
    let mut stack = vec![folder.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(rel) = path.strip_prefix(data) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                if !rel.ends_with("/SKILL.md") {
                    files.push(rel);
                }
            }
        }
    }
    files.sort();
    Ok(serde_json::json!({ "skill": name, "text": text, "files": files }))
}

/// `read_doc`: a text file of the repository's documentation, never anything else.
fn doc(data: &std::path::Path, path: &str) -> Result<Value, String> {
    let path = path.trim_start_matches("./");
    let allowed = path == "AGENTS.md"
        || (path.starts_with("docs/") && path.ends_with(".md"))
        || path.starts_with(".claude/skills/");
    if !allowed || path.split('/').any(|part| part == ".." || part.is_empty()) {
        return Err(format!(
            "{path}: read_doc reads AGENTS.md, docs/*.md and skills' files only"
        ));
    }
    let text = std::fs::read_to_string(data.join(path)).map_err(|e| format!("{path}: {e}"))?;
    Ok(serde_json::json!({ "path": path, "text": text }))
}

impl Shell {
    /// The MCP panel: server state, start and stop, the setting, and the command for
    /// Claude Code.
    pub(super) fn mcp_dialog(&mut self, ctx: &egui::Context) {
        if !self.mcp_open {
            return;
        }
        let command = self.claude_command();
        let running = self.mcp_port();
        let mut autostart = self.autostart;
        let mut toggle = false;
        let response = egui::Modal::new(Id::new("mcp"))
            .backdrop_color(egui::Color32::from_black_alpha(150))
            .frame(
                Frame::new()
                    .fill(RAISED)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.set_width(480.0);
                ui.label(RichText::new("MCP server for agents").size(14.0).color(TEXT));
                ui.add_space(4.0);
                let state = match (running, &self.mcp_error) {
                    (Some(port), _) => format!("Running on 127.0.0.1:{port}. Agents edit through the editor's commands: their steps undo like yours."),
                    (None, Some(error)) => error.clone(),
                    (None, None) => "Stopped.".into(),
                };
                ui.label(RichText::new(state).color(MUTED));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let label = if running.is_some() { "Stop" } else { "Start" };
                    toggle = ui.add(primary(label)).clicked();
                    ui.checkbox(&mut autostart, "Start with the editor");
                });
                ui.add_space(10.0);
                ui.label(RichText::new("Add it to Claude Code (in the repository):").color(MUTED).size(11.0));
                Frame::new()
                    .fill(BG)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(5)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(&command).monospace().color(SOFT).size(11.0)).wrap());
                    });
                ui.horizontal(|ui| {
                    if ui.button("Copy").clicked() {
                        ui.ctx().copy_text(command.clone());
                    }
                    ui.label(RichText::new("The token stays in your user folder; keep it private.").color(FAINT).size(11.0));
                });
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        self.mcp_open = false;
                    }
                });
            });
        if response.should_close() {
            self.mcp_open = false;
        }
        if autostart != self.autostart {
            self.autostart = autostart;
            store_autostart(self.user.as_deref(), autostart);
        }
        if toggle {
            if running.is_some() {
                self.stop_mcp();
            } else {
                self.start_mcp();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_and_differ() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}
