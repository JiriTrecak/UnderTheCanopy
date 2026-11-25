//! The shell's side of MCP (docs/editor.md): answering tool calls with the editor's own
//! state and commands, starting and stopping the server, its token and its setting.

use super::*;
use crate::mcp::{self, Call};
use crate::tools::{self, Reply, Timing};
use serde_json::json;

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
    user.is_some_and(|user| crate::settings::read(user).mcp_autostart)
}

/// The MCP side of the shell: the calls from the server's thread and the assistant's,
/// those waiting, the server, its token, its setting and its panel.
pub(super) struct Mcp {
    pub(super) calls: (
        std::sync::mpsc::Sender<Call>,
        std::sync::mpsc::Receiver<Call>,
    ),
    /// Calls that arrived while the window slept ([`Shell::wants_frame`]), served first.
    pub(super) queued: Vec<Call>,
    /// Calls answered in the order they came: those at the front that depend on the
    /// check wait for the check of the latest edits (`crate::tools::Timing`).
    pub(super) after_check: Vec<Call>,
    pub(super) server: Option<mcp::Server>,
    pub(super) token: String,
    /// The server starts with the editor (the setting).
    pub(super) autostart: bool,
    /// Why the server could not start.
    pub(super) error: Option<String>,
    /// The MCP panel is open.
    pub(super) open: bool,
}

impl Mcp {
    pub(super) fn new(user: Option<&std::path::Path>) -> Self {
        Self {
            calls: std::sync::mpsc::channel(),
            queued: Vec::new(),
            after_check: Vec::new(),
            server: None,
            token: token(user),
            autostart: autostart(user),
            error: None,
            open: false,
        }
    }
}

impl Shell {
    /// The port of the running server.
    pub fn mcp_port(&self) -> Option<u16> {
        self.mcp.server.as_ref().map(|s| s.port)
    }

    /// Starts the server on the port (`CANOPY_MCP_PORT`, else 7431); a taken port is
    /// shown in the MCP panel.
    pub fn start_mcp(&mut self) {
        if self.mcp.server.is_some() || self.store.is_none() {
            return;
        }
        match mcp::start(
            mcp::port(),
            self.mcp.token.clone(),
            self.mcp.calls.0.clone(),
        ) {
            Ok(server) => {
                self.mcp.server = Some(server);
                self.mcp.error = None;
            }
            Err(error) => {
                tracing::warn!(%error, "editor: MCP server");
                self.mcp.error = Some(format!("Port {} is taken: {error}", mcp::port()));
            }
        }
    }

    /// Stops the server.
    pub fn stop_mcp(&mut self) {
        self.mcp.server = None;
    }

    /// Takes in what finished between frames: a check, a cook, files changed on disk.
    pub(super) fn poll(&mut self) {
        let _span = tracing::info_span!("shell_poll").entered();
        if let Some(checker) = &mut self.checker {
            checker.poll();
        }
        self.poll_cook();
        self.follow_disk();
    }

    /// The command that adds the server to Claude Code.
    pub fn claude_command(&self) -> String {
        mcp::claude_command(mcp::port(), &self.mcp.token)
    }

    /// What the editor does each frame besides drawing: finished checks, files changed on
    /// disk, libraries, the next check and MCP's calls. A headless editor runs only this.
    pub fn tick(&mut self) {
        self.poll();
        if let Ok(package) = self.package.clone() {
            self.refresh_libraries(&package);
        }
        self.check();
        self.serve_calls();
    }

    /// Runs tool `name` with `args` at once, as an agent's call would (captures and
    /// tests). A tool that waits for the check waits here; one that answers later (a
    /// cook, a sound, a picture, a lab run) is refused.
    pub fn run_tool(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let tool = tools::spec(name).ok_or_else(|| format!("No tool {name}."))?;
        if tool.timing == Timing::AfterCheck {
            self.wait_for_check();
        }
        let (reply, mut answer) = tokio::sync::oneshot::channel();
        (tool.run)(self, args, reply);
        answer
            .try_recv()
            .unwrap_or_else(|_| Err(format!("{name} answers later; it cannot run at once")))
    }

    /// Blocks until the check of the latest edits has landed (captures and tests).
    fn wait_for_check(&mut self) {
        let until = Instant::now() + Duration::from_secs(60);
        while self.checking() && Instant::now() < until {
            self.check();
            if let Some(checker) = &mut self.checker {
                checker.poll();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Answers the tool calls that arrived. Until the package's first check lands
    /// nothing has its content to answer from (a headless server just started), so every
    /// call waits for it; a tool whose answer depends on the check waits for the check of
    /// the latest edits, including those of calls answered just before it.
    pub fn serve_calls(&mut self) {
        let arrived: Vec<Call> = std::mem::take(&mut self.mcp.queued)
            .into_iter()
            .chain(self.mcp.calls.1.try_iter())
            .collect();
        if self.first_check_pending() {
            self.mcp.queued = arrived;
        } else {
            self.mcp.after_check.extend(arrived);
        }
        while let Some(call) = self.mcp.after_check.first() {
            if call.tool.timing == Timing::AfterCheck && self.checking() {
                break;
            }
            let Call { tool, args, reply } = self.mcp.after_check.remove(0);
            (tool.run)(self, args, reply);
        }
        self.poll_images();
    }

    /// Whether the package has a checker whose first check has not finished yet.
    fn first_check_pending(&self) -> bool {
        self.store.is_some() && self.checker.as_ref().is_some_and(|c| c.report().is_none())
    }

    pub(crate) fn problems_value(&self) -> Value {
        let problems: Vec<Value> = self
            .checker
            .as_ref()
            .and_then(|c| c.report())
            .map(|r| {
                r.problems
                    .iter()
                    .map(|p| {
                        json!({
                            "file": p.file,
                            "document": p.document,
                            "location": p.location,
                            "message": p.message,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        json!({ "problems": problems })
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

    /// The element of `kind` a tool's argument names, as its package path: the path
    /// itself (with or without its `/file`), else the element whose id it is.
    pub(super) fn resolve(&self, kind: Kind, name: &str, file: &str) -> Result<String, String> {
        let name = name
            .trim_end_matches('/')
            .trim_end_matches(&format!("/{file}"));
        let editor = kind.label().to_lowercase();
        let elements = self
            .workspaces
            .get(&kind)
            .map(|w| w.library.elements())
            .unwrap_or_default();
        elements
            .iter()
            .find(|e| e.path == name)
            .or_else(|| elements.iter().find(|e| e.id == name))
            .map(|e| e.path.clone())
            .ok_or_else(|| {
                format!("{name}: not in {editor}; list_elements with editor {editor} lists them")
            })
    }

    /// The store, for an answer: none when the package did not open.
    fn tool_store(&mut self) -> Result<&mut Store, String> {
        self.store
            .as_mut()
            .ok_or_else(|| "The base package could not be opened.".to_string())
    }

    /// What `status` answers.
    pub(crate) fn status(&mut self) -> Result<Value, String> {
        let editor = self.current.label().to_lowercase();
        let open = self.active_document();
        let (problems, checking) = (self.problem_count(), self.checking());
        let package = self
            .package
            .as_ref()
            .map(|p| p.root.display().to_string())
            .unwrap_or_default();
        let store = self.tool_store()?;
        Ok(json!({
            "editor": editor,
            "open": open,
            "package": package,
            "unsaved": store.dirty(),
            "undo": store.undo_label(),
            "redo": store.redo_label(),
            "problems": problems,
            "checking": checking,
        }))
    }

    /// What `list_elements` answers: every element, or one editor's.
    pub(crate) fn list_elements(&mut self, editor: Option<String>) -> Result<Value, String> {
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
            for e in workspace.library.elements() {
                out.push(json!({
                    "editor": kind.label().to_lowercase(),
                    "id": e.id,
                    "name": e.name,
                    "document": e.document,
                }));
            }
        }
        if out.is_empty() && wanted.is_some() {
            let names: Vec<String> = KINDS.iter().map(|k| k.label().to_lowercase()).collect();
            return Err(format!("No such editor: {}.", names.join(", ")));
        }
        Ok(Value::Array(out))
    }

    /// What `read_document` answers.
    pub(crate) fn read_document(&mut self, document: &str) -> Result<Value, String> {
        let store = self.tool_store()?;
        let value = store
            .value(document)
            .ok_or_else(|| format!("{document}: no such document"))?;
        Ok(json!({
            "document": document,
            "unsaved": store.is_dirty(document),
            "value": value,
        }))
    }

    /// What `edit` answers: the commands as one undo step.
    pub(crate) fn edit(&mut self, label: &str, commands: Vec<Command>) -> Result<Value, String> {
        let document = commands
            .first()
            .map(|c| c.document().to_string())
            .ok_or("No commands.")?;
        let context = Context {
            editor: Kind::of_document(&document).unwrap_or(self.current),
            document,
            pointer: None,
        };
        let store = self.tool_store()?;
        store
            .run(label, context, commands)
            .map_err(|e| e.to_string())?;
        Ok(json!({ "done": label, "unsaved": store.dirty().len() }))
    }

    /// What `undo` answers.
    pub(crate) fn undo_step(&mut self) -> Result<Value, String> {
        let label = self.tool_store()?.undo_label().map(str::to_string);
        self.undo();
        label
            .map(|l| json!({ "undone": l }))
            .ok_or("Nothing to undo.".into())
    }

    /// What `redo` answers.
    pub(crate) fn redo_step(&mut self) -> Result<Value, String> {
        let label = self.tool_store()?.redo_label().map(str::to_string);
        self.redo();
        label
            .map(|l| json!({ "redone": l }))
            .ok_or("Nothing to redo.".into())
    }

    /// What `save` answers, once the check of the latest edits has landed: refused while
    /// it finds problems, unless `force`.
    pub(crate) fn save_checked(&mut self, force: bool) -> Result<Value, String> {
        let problems = self.problem_count().unwrap_or(0);
        if problems > 0 && !force {
            return Err(format!(
                "The check finds {problems} problems (see problems); fix them or save with force."
            ));
        }
        let written = self.tool_store()?.save().map_err(|e| e.to_string())?;
        Ok(json!({ "written": written }))
    }

    /// What `find_uses` answers.
    pub(crate) fn uses_value(&mut self, id: &str) -> Value {
        let uses: Vec<Value> = self
            .find_uses(id)
            .into_iter()
            .map(|u| json!({ "document": u.document, "pointer": u.pointer, "key": u.key }))
            .collect();
        Value::Array(uses)
    }

    /// What `rename_id` answers: the rail's Rename, as one step.
    pub(crate) fn rename_element(&mut self, document: &str, new: &str) -> Result<Value, String> {
        if !self.tool_store()?.exists(document) {
            return Err(format!("{document}: no such document"));
        }
        let old = self.id_of(document);
        if old.is_empty() {
            return Err(format!("{document}: no element id"));
        }
        let uses = self.find_uses(&old);
        let editor = Kind::of_document(document).unwrap_or(self.current);
        let store = self
            .store
            .as_mut()
            .ok_or("The base package could not be opened.")?;
        let edit = crate::ops::rename(document, &old, new, &self.ids, &uses, editor, |d| {
            store.value(d)
        })?;
        self.run_element_step(edit)?;
        Ok(json!({ "renamed": old, "to": new, "uses": uses.len() }))
    }

    /// What `delete_element` answers: the rail's Delete, as one step.
    pub(crate) fn delete_element(&mut self, document: &str) -> Result<Value, String> {
        if !self.tool_store()?.exists(document) {
            return Err(format!("{document}: no such document"));
        }
        let id = self.id_of(document);
        if id.is_empty() {
            return Err(format!("{document}: no element id"));
        }
        let uses = self.find_uses(&id);
        let editor = Kind::of_document(document).unwrap_or(self.current);
        let edit = crate::ops::delete(document, &id, &uses, editor)?;
        self.run_element_step(edit)?;
        Ok(json!({ "deleted": id, "document": document }))
    }

    /// Runs a step that changes which elements exist or their ids, so the libraries list
    /// them again at once.
    fn run_element_step(&mut self, edit: Edit) -> Result<(), String> {
        self.tool_store()?
            .run_merging(&edit.label, edit.context, edit.commands, None)
            .map_err(|e| e.to_string())?;
        if let Ok(package) = self.package.clone() {
            self.refresh_libraries(&package);
        }
        Ok(())
    }

    /// What `open` answers: the document shown in its editor, an outline in its
    /// campaign's Outline view at its step.
    pub(crate) fn open_document(&mut self, document: &str) -> Result<Value, String> {
        if !self.tool_store()?.exists(document) {
            return Err(format!("{document}: no such document"));
        }
        if Kind::of_document(document).is_none() {
            return Err(format!("{document}: no editor shows it"));
        }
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
        self.reveal_document(document);
        Ok(json!({ "opened": document, "editor": self.current.label().to_lowercase() }))
    }

    /// What `sound_events` answers.
    pub(crate) fn sound_events(&self) -> Result<Value, String> {
        let content = self.content()?;
        Ok(crate::sound::events(&content))
    }

    /// Starts a sound call on a thread of its own; it answers when ElevenLabs is done.
    pub(crate) fn start_sound(&mut self, call: crate::sound::Call, reply: Reply) {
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
    }

    /// Starts a cook; `cook` answers when it finishes.
    pub(crate) fn start_cook_for(&mut self, reply: Reply) {
        self.start_cook();
        self.cook_waiting.push(reply);
    }

    /// Answers `import_starcraft`: imports a map at once, or lists the machine's melee
    /// maps from a thread (it reads every candidate archive).
    pub(crate) fn start_import_starcraft(
        &mut self,
        args: crate::starcraft::ImportStarcraftArgs,
        reply: Reply,
    ) {
        if let (Some(source), Some(id)) = (&args.source, &args.id) {
            let folder = args
                .folder
                .as_deref()
                .unwrap_or(crate::map::DEFAULT_MAP_FOLDER);
            let answer = self
                .import_starcraft(source, id, folder)
                .map(|report| serde_json::to_value(report).unwrap_or_default());
            let _ = reply.send(answer);
            return;
        }
        let folders = self.starcraft.clone();
        std::thread::spawn(move || {
            let maps: Vec<Value> = crate::starcraft::find(&folders)
                .into_iter()
                .map(|m| json!({"name": m.name, "players": m.players, "file": m.file}))
                .collect();
            let _ = reply.send(Ok(json!({ "maps": maps })));
        });
    }

    /// What `import_asset` answers.
    pub(crate) fn import_asset_tool(
        &mut self,
        args: crate::assets::ImportArgs,
    ) -> Result<Value, String> {
        let request = crate::assets::Import {
            source: args.source.into(),
            id: args.id,
            name: args.name.unwrap_or_default(),
            kind: args.kind,
            folder: args.folder,
        };
        let document = self.import_asset(&request)?;
        Ok(json!({
            "imported": document,
            "next": "cook, then the asset can be named by definitions and scenery",
        }))
    }

    /// What `encounter` answers, on the content of the latest edits' check.
    pub(crate) fn encounter(
        &mut self,
        args: &crate::encounter::EncounterArgs,
    ) -> Result<Value, String> {
        let content = self.content()?;
        crate::encounter::headless(&content, args)
    }

    /// Starts a lab run on a thread of its own, on the content and scenario as they are
    /// now; it answers with the measures when the run ends.
    pub(crate) fn start_lab_run(&mut self, args: crate::lab::LabRunArgs, reply: Reply) {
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
    }

    /// What `read_skill` answers.
    pub(crate) fn read_skill(&self, name: Option<&str>) -> Result<Value, String> {
        skill(self.repository()?, name)
    }

    /// What `read_doc` answers.
    pub(crate) fn read_doc(&self, path: &str) -> Result<Value, String> {
        doc(self.repository()?, path)
    }

    fn repository(&self) -> Result<&std::path::Path, String> {
        self.data
            .as_deref()
            .ok_or_else(|| "The editor has no repository.".to_string())
    }

    /// What a lab run needs: the checked content and the scenario as the editor holds it.
    fn lab_job(
        &mut self,
        args: &crate::lab::LabRunArgs,
    ) -> Result<
        (
            std::sync::Arc<canopy_content::Content>,
            canopy_content::lab::Lab,
        ),
        String,
    > {
        let content = self.content()?;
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
            .and_then(|s| s.value(&document))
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
    args: &crate::lab::LabRunArgs,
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
        if !self.mcp.open {
            return;
        }
        let command = self.claude_command();
        let running = self.mcp_port();
        let mut autostart = self.mcp.autostart;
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
                let state = match (running, &self.mcp.error) {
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
                        self.mcp.open = false;
                    }
                });
            });
        if response.should_close() {
            self.mcp.open = false;
        }
        if autostart != self.mcp.autostart {
            self.mcp.autostart = autostart;
            if let Some(user) = &self.user {
                crate::settings::update(user, |s| s.mcp_autostart = autostart);
            }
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

    /// A copy of the repository's base package to save into: its documents copied, its
    /// big folders (art, maps, campaigns, pictures) linked, as `capture-screens` does.
    fn base_copy(name: &str) -> std::path::PathBuf {
        let base = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../base"));
        let copy =
            std::env::temp_dir().join(format!("canopy-editor-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&copy);
        fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
            std::fs::create_dir_all(to).unwrap();
            for entry in std::fs::read_dir(from).unwrap().flatten() {
                let target = to.join(entry.file_name());
                if entry.path().is_dir() {
                    copy_dir(&entry.path(), &target);
                } else {
                    std::fs::copy(entry.path(), target).unwrap();
                }
            }
        }
        std::fs::create_dir_all(&copy).unwrap();
        for entry in std::fs::read_dir(base).unwrap().flatten() {
            let target = copy.join(entry.file_name());
            let linked = ["assets", "maps", "campaigns", "previews"];
            if linked.contains(&entry.file_name().to_string_lossy().as_ref()) {
                #[cfg(unix)]
                std::os::unix::fs::symlink(entry.path(), &target).unwrap();
                #[cfg(windows)]
                std::os::windows::fs::symlink_dir(entry.path(), &target).unwrap();
            } else if entry.path().is_dir() {
                copy_dir(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
        copy
    }

    /// Sends tool `name`'s call as an agent would.
    fn call(
        shell: &Shell,
        name: &str,
        args: Value,
    ) -> tokio::sync::oneshot::Receiver<Result<Value, String>> {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let tool = tools::spec(name).unwrap();
        shell.mcp.calls.0.send(Call { tool, args, reply }).unwrap();
        answer
    }

    /// Runs the editor's frames until `answer` arrives.
    fn answered(
        shell: &mut Shell,
        answer: &mut tokio::sync::oneshot::Receiver<Result<Value, String>>,
    ) -> Result<Value, String> {
        let until = Instant::now() + Duration::from_secs(120);
        loop {
            shell.tick();
            if let Ok(answer) = answer.try_recv() {
                return answer;
            }
            assert!(Instant::now() < until, "no answer");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_save_sent_with_a_breaking_edit_is_judged_by_that_edits_check() {
        let root = base_copy("save-waits-for-its-check");
        let package = canopy_content::package::Package::open(&root).unwrap();
        let mut shell = Shell::new(Ok(package), None, None);
        let mut status = call(&shell, "status", json!({}));
        let status = answered(&mut shell, &mut status).unwrap();
        assert_eq!(status["problems"], 0, "the base package passes its check");
        // Both arrive in one frame: the save must wait for the check of the edit.
        let mut edit = call(
            &shell,
            "edit",
            json!({"label": "Break it", "commands": [{
                "op": "create",
                "document": "units/test/broken.json",
                "value": {"id": "unit.test.broken"},
            }]}),
        );
        let mut save = call(&shell, "save", json!({}));
        answered(&mut shell, &mut edit).unwrap();
        let refused = answered(&mut shell, &mut save).unwrap_err();
        assert!(refused.contains("problems"), "{refused}");
        assert!(!root.join("units/test/broken.json").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_undone_new_map_leaves_nothing_to_check() {
        let root = base_copy("undone-new-map");
        let package = canopy_content::package::Package::open(&root).unwrap();
        let data = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let mut shell = Shell::new(Ok(package), None, Some(data));
        shell.wait_for_check();
        let map = json!({"map": "undone-map"});
        let made = json!({"id": "undone-map", "size": 128, "folder": "test"});
        shell.run_tool("create_map", made).unwrap();
        // Its session is open, as an agent's look at it opens it.
        shell.run_tool("map_info", map).unwrap();
        shell.run_tool("undo", json!({})).unwrap();
        let problems = shell.run_tool("problems", json!({})).unwrap();
        assert_eq!(problems["problems"], json!([]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_rename_reaches_the_content_of_map_packages() {
        let root = base_copy("rename-into-maps");
        let package = canopy_content::package::Package::open(&root).unwrap();
        let mut shell = Shell::new(Ok(package), None, None);
        shell.tick();
        let child = "maps/test/test-match.utcm/units/child.json";
        let made = json!({"label": "Units", "commands": [
            {"op": "create", "document": "units/test/probe.json", "value": {"id": "unit.test.probe"}},
            {"op": "create", "document": child, "value": {"id": "unit.test.child", "base": "unit.test.probe"}},
        ]});
        shell.run_tool("edit", made).unwrap();
        let renamed = json!({"document": "units/test/probe.json", "new": "unit.test.renamed"});
        shell.run_tool("rename_id", renamed).unwrap();
        let read = shell
            .run_tool("read_document", json!({"document": child}))
            .unwrap();
        assert_eq!(read["value"]["base"], "unit.test.renamed");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn tokens_are_long_and_differ() {
        let (a, b) = (new_token(), new_token());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}
