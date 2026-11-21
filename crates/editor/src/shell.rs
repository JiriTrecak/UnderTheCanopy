//! The editor's frame (docs/editor.md, M1): the rail that switches editors, the header,
//! each editor's library, document tabs and inspector, and the assistant sidebar on the
//! right. Every edit goes through the [`Store`]: one undo history across editors, Cmd+S
//! saves every changed document, leaving with unsaved changes asks first.

use crate::checker::Checker;
use crate::document::{Command, Context, Outside, Store};
use crate::forms::Form;
use crate::icons::{self, Icon};
use crate::inspector::{self, Inspect, Request};
use crate::library::{Element, KINDS, Kind, Library, Node};
use crate::references::{self, Use};
use crate::tabs::{self, Doc, Edit, Viewer};
use crate::theme::*;
use crate::watch::Watch;
use crate::widgets::*;
use canopy_content::package::{Form as Storage, Package};
use egui::{
    Align, Frame, Id, Key, KeyboardShortcut, Layout, Margin, Modifiers, RichText, ScrollArea,
    Sense, Stroke, TextEdit, Ui, pos2, vec2,
};
use egui_dock::DockState;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod art;
mod campaigns;
mod maps;
mod pictures;
mod prompts;
mod serve;
pub(crate) use serve::skills;

/// The widest a notice in the header may grow (points); longer ones are cut short.
const NOTICE_WIDTH: f32 = 420.0;

/// One editor's state, kept while switching editors.
struct Workspace {
    library: Library,
    dock: DockState<Doc>,
    filter: String,
    /// The Assets library lists only the assets nothing names.
    unused_only: bool,
    /// Expanded library folders, by path.
    expanded: HashSet<String>,
    /// The field the last undo or redo changed (document, pointer), and when.
    highlight: Option<(String, String, Instant)>,
    /// An element was picked in the library this frame (the Load dialog closes).
    picked: bool,
}

impl Workspace {
    fn read(package: &Package, kind: Kind, data: Option<&std::path::Path>) -> Self {
        let library = Library::read(package, kind, data);
        // Several collections show one folder each, open.
        let expanded = if kind.sections().len() > 1 {
            library
                .nodes
                .iter()
                .filter_map(|n| match n {
                    Node::Folder { path, .. } => Some(path.clone()),
                    Node::Element(_) => None,
                })
                .collect()
        } else {
            HashSet::new()
        };
        Workspace {
            library,
            dock: DockState::new(Vec::new()),
            filter: String::new(),
            unused_only: false,
            expanded,
            highlight: None,
            picked: false,
        }
    }

    /// Opens `element`'s tab, or brings it forward in the view it shows; shows its folder
    /// in the library.
    fn open(&mut self, element: &Element) {
        if let Some(path) = self.dock.find_tab_from(|d| d.document == element.document) {
            let _ = self.dock.set_active_tab(path);
            self.dock.set_focused_node_and_surface(path.node_path());
        } else {
            self.dock.push_to_focused_leaf(Doc::new(element));
        }
        let parts: Vec<&str> = element.path.split('/').collect();
        for end in 1..parts.len() {
            self.expanded.insert(parts[..end].join("/"));
        }
    }

    /// The element whose document is `document`, from the library (or a stand-in for one
    /// it does not list, such as a new document).
    fn element(&self, document: &str) -> Element {
        let mut all = Vec::new();
        self.library.nodes.iter().for_each(|n| n.elements(&mut all));
        all.into_iter()
            .find(|e| e.document == document)
            .cloned()
            .unwrap_or_else(|| {
                let stem = document
                    .rsplit('/')
                    .next()
                    .unwrap_or(document)
                    .trim_end_matches(".json");
                Element {
                    id: stem.to_string(),
                    name: stem.to_string(),
                    path: document.to_string(),
                    document: document.to_string(),
                }
            })
    }
}

/// A dialog about one element.
enum Dialog {
    Rename {
        document: String,
        old: String,
        new: String,
    },
    Delete {
        document: String,
        id: String,
    },
    Create {
        kind: Kind,
        /// Index into the editor's sections.
        section: usize,
        folder: String,
        id: String,
    },
    /// Art copied in as a new asset folder.
    Import {
        source: String,
        id: String,
        name: String,
        kind: String,
        folder: String,
    },
    /// A StarCraft II map imported as a new map package: the file, the maps found on
    /// this machine (read once), the new id and folder.
    ImportStarcraft {
        source: String,
        found: Option<Vec<crate::starcraft::Found>>,
        id: String,
        folder: String,
    },
    /// A new campaign package in `campaigns/`: its id, name and race, and the races.
    NewCampaign {
        id: String,
        name: String,
        race: String,
        races: Vec<(String, String)>,
    },
    /// A new map package in `maps/<group>/`.
    NewMap {
        group: String,
        id: String,
        name: String,
        size: u32,
        biome: String,
        biomes: Vec<String>,
    },
}

/// The map of a session that has one (checked before scenes are made).
fn map_of(session: &crate::map::Session) -> &canopy_content::map::UtcMap {
    session
        .map
        .as_ref()
        .expect("scenes are made for a loaded map")
}

/// What map scenes are built from.
struct Resources {
    pack: Arc<canopy_assets::Pack>,
    looks: HashMap<String, canopy_scene::Look>,
}

impl Resources {
    /// The cooked pack of the data folder `data`; looks load as scenes ask for them.
    fn open(data: Option<&std::path::Path>) -> Result<Self, String> {
        let data = data.ok_or("no data folder")?;
        let path =
            canopy_assets::find_pack(data).ok_or("no cooked asset pack (run `just cook`)")?;
        let pack = canopy_assets::Pack::open(&path).map_err(|e| e.to_string())?;
        Ok(Resources {
            pack: Arc::new(pack),
            looks: HashMap::new(),
        })
    }
}

/// Where leaving the editor goes once unsaved changes are settled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Leave {
    Menu,
    Quit,
}

pub struct Shell {
    package: Result<Package, String>,
    store: Option<Store>,
    current: Kind,
    workspaces: HashMap<Kind, Workspace>,
    /// Whether the library (the list on the left) shows.
    library: bool,
    /// The Maps editor's library, in its Load dialog (D142), is open.
    map_load: bool,
    /// The open map's name being typed in the header: (map root, text).
    map_name: Option<(String, String)>,
    /// The assistant's sidebar shows, and the assistant itself (its threads and the turn
    /// at work, which goes on while the sidebar is closed).
    assistant: bool,
    chat: crate::assistant::Assistant,
    /// Asking about unsaved changes before leaving.
    leaving: Option<Leave>,
    /// Test in game asked while the open map has unsaved edits: whether with AI.
    test_ask: Option<bool>,
    /// A tab asked to close while its document has unsaved edits: (editor, document).
    closing: Option<(Kind, String)>,
    /// The map the Maps editor had open last (the user folder's editor state), and
    /// whether the editor has shown Maps yet (it opens that map again then, if none is).
    last_map: Option<String>,
    map_restored: bool,
    /// The editor shown last (the user folder's editor state): the one a start opens,
    /// Maps when none is remembered.
    last_editor: Kind,
    /// A short message in the header (saved, an error) and when it was set.
    notice: Option<(String, bool, Instant)>,
    /// The loader's check of the package with the unsaved edits, and the generation of
    /// the store it was last asked for.
    checker: Option<Checker>,
    checked: Option<u64>,
    /// The problems list is open.
    problems_open: bool,
    /// Asking whether to save although the check found problems.
    confirm_save: bool,
    /// Files changed on disk.
    watch: Option<Watch>,
    /// The lab's scenario folder ([`crate::lab`]).
    lab_watch: Option<Watch>,
    /// Every element id (pickers) and every element by id, and the store's structure
    /// count the libraries match.
    ids: Vec<String>,
    index: std::collections::BTreeMap<String, crate::overview::Entry>,
    /// The trail of links followed (editor and document), for Back and Forward.
    back: Vec<(Kind, String)>,
    forward: Vec<(Kind, String)>,
    /// (structure, the latest change of a campaign's own documents): the Maps library
    /// lists missions in their campaign's step order.
    structure: Option<(u64, u64)>,
    /// The structure the libraries were last read at, and which of them to read again
    /// when only files on disk changed (a save writes the documents it lists anew, so
    /// their names show): `None` reads them all.
    read_at: Option<(u64, u64)>,
    reread: Option<Vec<Kind>>,
    /// The libraries holding unsaved documents when they were last read (`None`: all).
    dirty_at_read: Option<Vec<Kind>>,
    /// Uses of an id: (document, the latest change of a JSON document, uses). Grids hold
    /// no ids, so a brush stroke keeps them.
    uses: Option<(String, u64, Vec<Use>)>,
    /// An open rename, delete or create dialog.
    dialog: Option<Dialog>,
    /// The user folder (the MCP token, the editor's settings).
    user: Option<std::path::PathBuf>,
    /// MCP: tool calls from the server's thread, the server, its token, setting and panel.
    calls: (
        std::sync::mpsc::Sender<crate::mcp::Call>,
        std::sync::mpsc::Receiver<crate::mcp::Call>,
    ),
    /// Calls that arrived while the window slept ([`Shell::wants_frame`]), served first.
    queued_calls: Vec<crate::mcp::Call>,
    /// When work held back this frame is due (a map's scene after a stroke): the window
    /// draws only on change, so it wakes then.
    wake: Option<Duration>,
    server: Option<crate::mcp::Server>,
    token: String,
    autostart: bool,
    mcp_error: Option<String>,
    mcp_open: bool,
    /// The viewport: last frame's picture, why it cannot draw, this frame's request and
    /// its camera.
    pub viewport_texture: Option<egui::TextureId>,
    /// A map's scene's last picture, and the stages' (an ability's or effect's, the lab's).
    pub viewport_texture_scene: Option<egui::TextureId>,
    pub viewport_texture_encounter: Option<egui::TextureId>,
    /// The second viewport's last picture: the split view's generated world.
    pub viewport_texture_generated: Option<egui::TextureId>,
    /// The atmosphere workbench's extra panes' last pictures, and its first pane read
    /// back (the scopes, the eyedropper).
    pub viewport_pane_textures: Vec<egui::TextureId>,
    pub stage_readback: Option<crate::stage::Readback>,
    /// Atmosphere workbenches by document (D124), and every map to see them on as of a
    /// store generation.
    atmospheres: HashMap<String, crate::atmosphere::workbench::Session>,
    map_list: (u64, Vec<(String, String)>),
    /// Set when a cook finished: the viewports open the pack again.
    pub reload_pack: bool,
    /// The cook running, and the MCP calls waiting for it.
    cooking: Option<std::thread::JoinHandle<Result<String, String>>>,
    /// The open ground texture's pictures for the inspector: its document and them, or
    /// why they cannot be read.
    ground_picture: Option<(String, Result<crate::ground::picture::Picture, String>)>,
    /// A Poly Haven ground texture being imported (Assets › +): the zip's name and the
    /// import's outcome when its thread is done.
    polyhaven: Option<(
        String,
        std::sync::mpsc::Receiver<Result<crate::ground::polyhaven::Imported, String>>,
    )>,
    cook_waiting: Vec<tokio::sync::oneshot::Sender<Result<Value, String>>>,
    /// Outline pictures being painted (`crate::images`), and the calls waiting for them.
    image_jobs: Vec<pictures::ImageJob>,
    pub viewport_error: Option<String>,
    pub shot: Option<crate::stage::Shot>,
    orbit: crate::stage::Orbit,
    /// The preview's clip playing, and the clips of the model last previewed.
    clip: Option<usize>,
    clips: Option<(String, Vec<(String, f32)>)>,
    /// Assets nothing names, as of a store generation; the text of the repository's config
    /// and code and of the documents the libraries do not list (read once), where some
    /// assets are named too.
    unused: Option<(u64, std::collections::BTreeSet<String>)>,
    outside: Option<String>,
    /// Open maps, what their scenes need (the pack, each biome's look), and the map scene
    /// to draw this frame.
    maps: HashMap<String, crate::map::Session>,
    /// The Ground textures window and the outside textures shown (D171).
    ground: crate::ground::Lab,
    resources: Option<Result<Resources, String>>,
    /// No looks (while the pack cannot open).
    no_looks: HashMap<String, canopy_scene::Look>,
    data: Option<std::path::PathBuf>,
    pub scene: Option<crate::stage::SceneShot>,
    /// The split view's generated world to draw this frame, in the second viewport.
    pub scene_generated: Option<crate::stage::SceneShot>,
    /// Abilities' stages by document, the looks their grounds asked for, and the
    /// encounter to draw this frame.
    encounters: HashMap<String, crate::encounter::Session>,
    /// Effects' graph canvases and previews (D113).
    graphs: HashMap<String, crate::tabs::GraphDoc>,
    /// The node previews to draw after this frame's UI, and the atlas showing the last.
    pub thumbs: Option<crate::node_previews::Request>,
    pub thumbs_texture: Option<egui::TextureId>,
    /// The lab's open scenarios, by document.
    labs: HashMap<String, crate::lab::Session>,
    wanted_looks: Vec<String>,
    pub encounter: Option<crate::stage::EncounterShot>,
    /// The stage drawn this frame plays (its take or run steps in the interface's frames).
    pub encounter_playing: bool,
    /// Test in game, asked for this frame.
    pub test: Option<crate::Test>,
    /// `problems` calls waiting for the current check.
    waiting: Vec<tokio::sync::oneshot::Sender<Result<Value, String>>>,
    /// `encounter` calls waiting for the current check.
    encounter_waiting: Vec<(
        crate::mcp::EncounterArgs,
        tokio::sync::oneshot::Sender<Result<Value, String>>,
    )>,
    /// Campaign views' thumbnails, states and requests.
    campaigns: crate::campaign::view::Shared,
    /// The editor is done: back to the menu, or quit the game.
    pub close: Option<Leave>,
}

impl Shell {
    pub fn new(
        package: Result<Package, String>,
        user: Option<std::path::PathBuf>,
        data: Option<std::path::PathBuf>,
    ) -> Self {
        let _span = tracing::info_span!("editor_shell").entered();
        let mut store = package.as_ref().ok().map(|p| Store::new(&p.root));
        let checker = package.as_ref().ok().cloned().map(Checker::new);
        let watch = package.as_ref().ok().and_then(|p| Watch::new(&p.root));
        // The combat lab's scenarios live beside the package, never in it (never shipped).
        let labs = data
            .as_ref()
            .map(|d| d.join(canopy_content::lab::LABS_FOLDER));
        let lab_watch = labs
            .as_ref()
            .and_then(|l| Watch::mounted(l, crate::lab::PREFIX));
        if let (Some(store), Some(labs)) = (store.as_mut(), labs.as_ref()) {
            store.mount(crate::lab::MOUNT_NAME, labs);
        }
        let chat = crate::assistant::Assistant::new(user.clone(), data.clone());
        let token = serve::token(user.as_deref());
        let autostart = serve::autostart(user.as_deref());
        let last_map = prompts::last_map(user.as_deref());
        let last_editor = prompts::last_editor(user.as_deref());
        Self {
            calls: std::sync::mpsc::channel(),
            queued_calls: Vec::new(),
            wake: None,
            server: None,
            token,
            autostart,
            mcp_error: None,
            mcp_open: false,
            waiting: Vec::new(),
            encounter_waiting: Vec::new(),
            test: None,
            viewport_texture: None,
            viewport_texture_scene: None,
            viewport_texture_encounter: None,
            viewport_texture_generated: None,
            viewport_pane_textures: Vec::new(),
            stage_readback: None,
            atmospheres: HashMap::new(),
            map_list: (u64::MAX, Vec::new()),
            viewport_error: None,
            shot: None,
            orbit: crate::stage::Orbit::default(),
            clip: None,
            clips: None,
            reload_pack: false,
            cooking: None,
            ground_picture: None,
            polyhaven: None,
            cook_waiting: Vec::new(),
            image_jobs: Vec::new(),
            unused: None,
            outside: None,
            maps: HashMap::new(),
            ground: Default::default(),
            resources: None,
            no_looks: HashMap::new(),
            data,
            scene: None,
            scene_generated: None,
            encounters: HashMap::new(),
            graphs: HashMap::new(),
            thumbs: None,
            thumbs_texture: None,
            labs: HashMap::new(),
            wanted_looks: Vec::new(),
            encounter: None,
            encounter_playing: false,
            user,
            watch,
            lab_watch,
            ids: Vec::new(),
            index: Default::default(),
            back: Vec::new(),
            forward: Vec::new(),
            structure: None,
            read_at: None,
            reread: None,
            dirty_at_read: None,
            uses: None,
            dialog: None,
            checker,
            checked: None,
            problems_open: false,
            confirm_save: false,
            package,
            store,
            current: last_editor,
            workspaces: HashMap::new(),
            library: true,
            map_load: false,
            map_name: None,
            assistant: false,
            chat,
            leaving: None,
            test_ask: None,
            closing: None,
            last_map,
            map_restored: false,
            last_editor,
            notice: None,
            campaigns: Default::default(),
            close: None,
        }
    }

    /// Leaves now, or asks first when there are unsaved changes.
    pub fn leave(&mut self, to: Leave) {
        if self.store.as_ref().is_some_and(|s| !s.dirty().is_empty()) {
            self.leaving = Some(to);
        } else {
            self.close = Some(to);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let span = tracing::info_span!("shell_poll").entered();
        if let Some(checker) = &mut self.checker {
            checker.poll();
        }
        self.poll_cook();
        self.follow_disk();
        drop(span);
        self.shortcuts(ui.ctx());
        self.rail(ui);
        // A call waiting for the user's approval brings the sidebar back.
        if self
            .chat
            .running
            .as_ref()
            .is_some_and(|r| r.approval.is_some())
        {
            self.assistant = true;
        }
        if self.assistant {
            let _span = tracing::info_span!("shell_assistant").entered();
            self.assistant(ui);
        } else {
            self.chat.poll();
        }
        let span = tracing::info_span!("shell_header").entered();
        self.header(ui);
        self.problems(ui);
        drop(span);
        let Ok(package) = &self.package else {
            egui::CentralPanel::no_frame()
                .frame(Frame::new().fill(MAIN))
                .show(ui, |ui| {
                    let error = self.package.as_ref().err().cloned().unwrap_or_default();
                    empty(ui, "The base package could not be opened", &error);
                });
            return;
        };
        let package = package.clone();
        let derived = tracing::info_span!("shell_derived").entered();
        self.refresh_libraries(&package);
        self.follow_last_map();
        self.follow_last_editor();
        let kind = self.current;
        // The content lags behind edits that do not pass the check.
        let stale = self.problem_count().is_some_and(|n| n > 0);
        let active = self.active_document();
        let uses = active.as_deref().map(|d| self.uses_of(d));
        let (can_rename, can_delete) = match active.as_deref().and_then(Kind::collection_of) {
            Some((_, collection)) => (
                matches!(collection.form, Storage::Files | Storage::Folders(_)),
                // An asset goes with its folder (document.rs, on save).
                collection.form == Storage::Files
                    || active
                        .as_deref()
                        .is_some_and(|d| d.starts_with("assets/") && d.ends_with("/asset.json")),
            ),
            None => (false, false),
        };
        let subject = active.as_deref().and_then(|d| self.subject(d));
        self.load_ground_picture(ui.ctx(), active.as_deref());
        let clips = match &subject {
            Some((model, _)) => self.model_clips(model),
            None => Vec::new(),
        };
        if let Some(root) = active.as_deref().and_then(crate::map::root_of) {
            self.prepare_map(root);
        }
        // An atmosphere's workbench sees it on a map's generated world.
        let atmosphere_map = active
            .as_deref()
            .filter(|d| crate::tabs::is_atmosphere(d))
            .and_then(|d| {
                self.refresh_map_list();
                self.atmospheres
                    .get(d)
                    .and_then(|s| s.stage.clone())
                    .or_else(|| self.map_list.1.first().map(|(r, _)| r.clone()))
            });
        if let Some(root) = &atmosphere_map {
            let session = self
                .maps
                .entry(root.clone())
                .or_insert_with(|| crate::map::Session::new(root));
            // The stage shows the detailed world: its Detail mode's.
            crate::world::toolbar::enter_mode(
                &mut session.blocks,
                crate::world::toolbar::Mode::Detail,
            );
            if std::mem::take(&mut session.blocks.restage) {
                session.stale = true;
            }
            self.prepare_map(root);
        }
        let unused_assets =
            if kind == Kind::Assets && self.workspaces.get(&kind).is_some_and(|w| w.unused_only) {
                self.unused_assets()
            } else {
                Default::default()
            };
        let span = tracing::info_span!("campaign_lists").entered();
        let campaign_maps = self.campaign_maps();
        let campaign_list = self.campaign_list();
        drop(span);
        let version = package.manifest.version.to_string();
        drop(derived);
        let workspace = self
            .workspaces
            .get_mut(&kind)
            .expect("every editor's library is read");
        let store = self.store.as_mut().expect("a store with the package");
        let mut edits = Vec::new();
        let unused = (kind == Kind::Assets && workspace.unused_only).then_some(&unused_assets);
        let cooking = self.cooking.is_some();
        // The maps editor can hide its properties (the map view's top bar).
        let panels = if kind == Kind::Maps {
            crate::world::Panels::get(ui.ctx())
        } else {
            crate::world::Panels::default()
        };
        let LibraryAction {
            create,
            import,
            import_ground,
            cook,
        } = if kind == Kind::Maps {
            // The Maps editor has no library panel: its library is the Load dialog (D142).
            if self.map_load {
                let _span = tracing::info_span!("shell_library").entered();
                let (action, close) = library_dialog(ui.ctx(), workspace, store, &package);
                if close {
                    self.map_load = false;
                }
                action
            } else {
                LibraryAction::default()
            }
        } else if self.library {
            let _span = tracing::info_span!("shell_library").entered();
            library_panel(ui, kind, workspace, store, &package, unused, cooking)
        } else {
            LibraryAction::default()
        };
        // The Maps editor's own panel (the map's settings, or what is selected) stands in
        // for the properties.
        let request = if !panels.properties
            || kind == Kind::Maps
            || kind == Kind::Atmospheres
            || kind == Kind::Campaigns
            || kind == Kind::Lab
        {
            None
        } else {
            let _span = tracing::info_span!("shell_inspector").entered();
            inspector::show(
                ui,
                &mut workspace.dock,
                Inspect {
                    kind,
                    store,
                    edits: &mut edits,
                    uses: uses.as_deref(),
                    can_rename,
                    can_delete,
                    ground: self
                        .ground_picture
                        .as_ref()
                        .filter(|(d, _)| active.as_deref() == Some(d.as_str()))
                        .map(|(_, p)| p.as_ref().map_err(String::as_str)),
                    preview: subject.map(|(model, scale)| inspector::Preview {
                        model,
                        scale,
                        texture: self.viewport_texture,
                        error: self.viewport_error.as_deref(),
                        orbit: &mut self.orbit,
                        shot: &mut self.shot,
                        clips,
                        clip: &mut self.clip,
                    }),
                },
            )
        };
        if workspace
            .highlight
            .as_ref()
            .is_some_and(|h| h.2.elapsed() > Duration::from_secs(2))
        {
            workspace.highlight = None;
        }
        // The window draws only on change: it wakes when the highlight goes.
        if let Some(h) = &workspace.highlight {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(2010).saturating_sub(h.2.elapsed()));
        }
        let highlight = workspace.highlight.clone();
        let mut opens = Vec::new();
        let mut new_ability = None;
        let mut try_with = None;
        let mut map_size = None;
        let mut generated_size = None;
        let mut preview: Option<String> = None;
        let content = self.checker.as_ref().and_then(|c| c.content().cloned());
        // The ability stages', the effect previews' and the lab's grounds: the pack, and the
        // looks they asked for.
        if kind == Kind::Abilities || kind == Kind::Lab || kind == Kind::Effects {
            let resources = self
                .resources
                .get_or_insert_with(|| Resources::open(self.data.as_deref()));
            if let (Ok(resources), Some(data)) = (resources, &self.data) {
                for biome in self.wanted_looks.drain(..) {
                    if resources.looks.contains_key(&biome) {
                        continue;
                    }
                    match canopy_scene::Look::load(data, &biome) {
                        Ok(look) => {
                            resources.looks.insert(biome, look);
                        }
                        Err(error) => tracing::warn!(%error, %biome, "editor: stage look"),
                    }
                }
            }
        }
        let (pack, looks) = match &self.resources {
            Some(Ok(r)) => (Some(&r.pack), &r.looks),
            _ => (None, &self.no_looks),
        };
        let mut encounter_size = None;
        let mut lab_size = None;
        let mut atmosphere_request = None;
        let readback = self.stage_readback.take();
        let mut closing = None;
        let documents = tracing::info_span!("shell_documents").entered();
        tabs::documents(
            ui,
            kind,
            &mut workspace.dock,
            &mut Viewer {
                kind,
                store,
                edits: &mut edits,
                ids: &self.ids,
                highlight: highlight.as_ref().map(|h| (h.0.as_str(), h.1.as_str())),
                index: &self.index,
                uses: active.as_deref().zip(uses.as_deref()),
                opens: &mut opens,
                create: &mut new_ability,
                try_with: &mut try_with,
                maps: &mut self.maps,
                ground: &mut self.ground,
                content,
                scene_texture: self.viewport_texture_scene,
                encounter_texture: self.viewport_texture_encounter,
                map_size: &mut map_size,
                generated_texture: self.viewport_texture_generated,
                generated_size: &mut generated_size,
                preview: &mut preview,
                root: Some(package.root.clone()),
                encounters: &mut self.encounters,
                graphs: &mut self.graphs,
                thumbs: &mut self.thumbs,
                thumbs_texture: self.thumbs_texture,
                labs: &mut self.labs,
                lab_size: &mut lab_size,
                atmospheres: &mut self.atmospheres,
                atmosphere_request: &mut atmosphere_request,
                map_list: &self.map_list.1,
                pane_textures: &self.viewport_pane_textures,
                readback: readback.as_ref(),
                user: self.user.as_deref(),
                closing: &mut closing,
                pack,
                looks,
                wanted_looks: &mut self.wanted_looks,
                encounter_size: &mut encounter_size,
                stale,
                campaigns: &mut self.campaigns,
                campaign_maps: &campaign_maps,
                campaign_list: &campaign_list,
                version: &version,
            },
        );
        drop(documents);
        // A tab's × on unsaved edits asks first (the tab stays till it is answered).
        if let Some(document) = closing {
            self.closing = Some((kind, document));
        }
        let span = tracing::info_span!("shell_after").entered();
        if let Some((document, size)) = encounter_size
            && let Some(session) = self.encounters.get(&document)
        {
            self.encounter = session.shot(size);
            self.encounter_playing = session.playing();
        }
        if let Some((document, size)) = lab_size
            && let Some(session) = self.labs.get(&document)
        {
            self.encounter = session.shot(size);
            self.encounter_playing = session.playing();
        }
        if let Some(root) = preview {
            match self.write_preview(&root) {
                Ok(_) => self.say(
                    "Wrote the preview; cook to see it in the game.".into(),
                    false,
                ),
                Err(error) => self.say(error, true),
            }
        }
        let ground_generated = generated_size
            .as_ref()
            .and_then(|(root, _)| self.ground_shot(root));
        let ground_scene = map_size
            .as_ref()
            .map(|(root, _)| root)
            .or(atmosphere_request.as_ref().map(|r| &r.stage))
            .and_then(|root| self.ground_shot(&root.clone()));
        if let Some((root, size)) = generated_size
            && let Some(session) = self.maps.get(&root)
            && let (Some(scene), Some(map)) = (&session.scene_generated, &session.map)
        {
            let ground =
                crate::map::tools::ground_at(map, session.camera.focus[0], session.camera.focus[1]);
            self.scene_generated = Some(crate::stage::SceneShot {
                root: root.clone(),
                scene: scene.clone(),
                camera: session.camera,
                ground,
                size,
                overlay: session.overlay.clone(),
                panes: Vec::new(),
                read: false,
                reference: session.blocks.reference.overlay(),
                details: session.details.clone(),
                ground_look: ground_generated,
            });
        }
        if let Some(request) = atmosphere_request
            && !request.panes.is_empty()
            && let Some(session) = self.maps.get(&request.stage)
            && let (Some(scene), Some(map)) = (&session.scene, &session.map)
        {
            let ground =
                crate::map::tools::ground_at(map, session.camera.focus[0], session.camera.focus[1]);
            self.scene = Some(crate::stage::SceneShot {
                root: request.stage.clone(),
                scene: scene.clone(),
                camera: session.camera,
                ground,
                size: request.size,
                overlay: Default::default(),
                panes: request.panes,
                read: request.read,
                reference: None,
                details: None,
                ground_look: ground_scene.clone(),
            });
        }
        if let Some((root, size)) = map_size
            && let Some(session) = self.maps.get(&root)
            && let (Some(scene), Some(map)) = (&session.scene, &session.map)
        {
            let ground =
                crate::map::tools::ground_at(map, session.camera.focus[0], session.camera.focus[1]);
            self.scene = Some(crate::stage::SceneShot {
                root: root.clone(),
                scene: scene.clone(),
                camera: session.camera,
                ground,
                size,
                overlay: session.overlay.clone(),
                panes: Vec::new(),
                read: false,
                reference: session.blocks.reference.overlay(),
                // The split view's details lie on its generated half.
                details: session
                    .details
                    .clone()
                    .filter(|_| session.blocks.view == crate::world::View::Generated),
                ground_look: ground_scene,
            });
        }
        for edit in edits {
            self.run(edit);
        }
        self.ground_requests();
        self.polyhaven_done(ui.ctx());
        self.campaign_requests();
        if let Some(id) = opens.pop() {
            self.open_id(&id);
        }
        if let Some(unit) = try_with {
            match self.testable() {
                Some(content) => {
                    self.test = Some(crate::Test {
                        content,
                        map: None,
                        map_package: None,
                        encounter: Some(unit),
                        campaign: None,
                        autoplay: false,
                    });
                }
                None => self.say(
                    "Fix the problems first: the game loads only a package that passes the check"
                        .into(),
                    true,
                ),
            }
        }
        if let Some(prefix) = new_ability {
            self.start_create(Kind::Abilities);
            if let Some(Dialog::Create { id, folder, .. }) = &mut self.dialog {
                *id = prefix;
                folder.clear();
            }
        }
        if create {
            self.start_create(kind);
        }
        if import && kind == Kind::Maps {
            self.dialog = Some(Dialog::ImportStarcraft {
                source: String::new(),
                found: None,
                id: String::new(),
                folder: "skirmish".into(),
            });
        } else if import {
            self.dialog = Some(Dialog::Import {
                source: String::new(),
                id: String::new(),
                name: String::new(),
                kind: String::new(),
                folder: String::new(),
            });
        }
        if import_ground {
            self.start_polyhaven();
        }
        if cook {
            self.start_cook();
        }
        match request {
            Some(Request::Rename(document)) => {
                let old = self.id_of(&document);
                self.dialog = Some(Dialog::Rename {
                    new: old.clone(),
                    old,
                    document,
                });
            }
            Some(Request::Delete(document)) => {
                let id = self.id_of(&document);
                self.dialog = Some(Dialog::Delete { document, id });
            }
            Some(Request::Reveal(document)) => self.reveal_document(&document),
            None => {}
        }
        drop(span);
        self.check();
        self.conflict_dialog(ui.ctx());
        self.leave_dialog(ui.ctx());
        self.save_dialog(ui.ctx());
        self.test_dialog(ui.ctx());
        self.close_dialog(ui.ctx());
        self.element_dialog(ui.ctx());
        self.mcp_dialog(ui.ctx());
        let _span = tracing::info_span!("shell_serve").entered();
        self.serve_calls();
        if let Some(after) = self.wake.take() {
            ui.ctx().request_repaint_after(after);
        }
    }

    /// Every map package of the base package (`maps/<group>/<id>.utcm`) with its name,
    /// read again when the store changed.
    fn refresh_map_list(&mut self) {
        let (Some(store), Ok(package)) = (&self.store, &self.package) else {
            return;
        };
        let generation = store.generation();
        if self.map_list.0 == generation {
            return;
        }
        let mut list = Vec::new();
        let maps = package.root.join("maps");
        for group in std::fs::read_dir(&maps).into_iter().flatten().flatten() {
            for entry in std::fs::read_dir(group.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str())
                    != Some(canopy_content::package::MAP_EXTENSION)
                {
                    continue;
                }
                let (Some(group), Some(file)) = (
                    group.file_name().to_str().map(str::to_string),
                    path.file_name()
                        .and_then(|f| f.to_str())
                        .map(str::to_string),
                ) else {
                    continue;
                };
                let root = format!("maps/{group}/{file}");
                let name = std::fs::read(path.join("package.json"))
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                    .and_then(|p| p.get("name").and_then(Value::as_str).map(str::to_string))
                    .unwrap_or_else(|| file.trim_end_matches(".utcm").to_string());
                list.push((root, name));
            }
        }
        list.sort_by_key(|(_, n)| n.to_lowercase());
        self.map_list = (generation, list);
    }

    /// Starts the MCP server when the setting asks for it.
    pub fn autostart_mcp(&mut self) {
        if self.autostart {
            self.start_mcp();
        }
    }

    /// The model the open document shows in the viewport, and its scale: a definition's
    /// look or an asset's model, from the last load that passed the check.
    fn subject(&self, document: &str) -> Option<(String, f32)> {
        let content = self.checker.as_ref()?.content()?;
        let (_, collection) = Kind::collection_of(document)?;
        let id = Kind::of_document(document)
            .and_then(|k| self.workspaces.get(&k))
            .map(|w| w.element(document).id)?;
        let look = match collection.dir {
            "units" | "buildings" | "items" | "resources" => content.look(&id),
            "assets" | "scenery" => content.asset(&id),
            _ => None,
        }?;
        Some((look.file.clone()?, look.scale.unwrap_or(1.0) as f32))
    }

    /// Loads the map at `root` from the store when it changed (an undo, MCP, a file on disk)
    /// and places its scene again when it changed, at most every 150 ms while a stroke
    /// paints; its world is made again only when what it is made from changed
    /// ([`crate::map::WorldKey`], D145), the generated one on another thread. The split
    /// view's generated world follows [`crate::map::GENERATE_AFTER`] after the last change.
    fn prepare_map(&mut self, root: &str) {
        let _span = tracing::info_span!("prepare_map").entered();
        self.load_map(root);
        // The biomes' documents as checked: a change to one places the scene again, and
        // makes its world again only when it changed more than the terrain takes in place.
        let biomes = self.store.as_ref().map_or(0, |s| {
            s.latest_revision(|p| p.starts_with(crate::ground::BIOMES))
        });
        let checked = !self.checking();
        let Some(session) = self.maps.get_mut(root) else {
            return;
        };
        if checked && session.biome_seen != biomes {
            session.biome_seen = biomes;
            session.stale = true;
        }
        let split = session.blocks.view == crate::world::View::Split;
        if !split {
            session.scene_generated = None;
            session.generated_due = None;
        }
        // What Place holds has its model loaded, for its ghost.
        let ghost = self
            .checker
            .as_ref()
            .and_then(|c| c.content().cloned())
            .filter(|_| session.blocks.tool == crate::world::BlockTool::Place)
            .and_then(|content| crate::world::ghost_look(&content, &session.blocks.placing));
        if ghost != session.scene_ghost {
            session.stale = true;
        }
        // Worlds made on other threads: placed in at once, the newest change following.
        let mut i = 0;
        while i < session.jobs.len() {
            match session.jobs[i].done.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => i += 1,
                done => {
                    let job = session.jobs.remove(i);
                    match done {
                        Ok(Ok(mut built)) => {
                            session.error = None;
                            session.worlds += 1;
                            built.id = session.worlds;
                            if job.generated {
                                session.made_generated = Some(Arc::new(built));
                                session.generated_due =
                                    Some(Instant::now() - crate::map::GENERATE_AFTER);
                            } else {
                                session.made = Some(Arc::new(built));
                                session.stale = true;
                                session.last_build = None;
                            }
                        }
                        Ok(Err(error)) => {
                            session.error = Some(error);
                            session.failed = true;
                        }
                        Err(_) => {
                            session.error = Some("the world's maker stopped".into());
                            session.failed = true;
                        }
                    }
                }
            }
        }
        // A world that waited for a drag is made once it ends.
        if session.after_drag && session.blocks.drag.is_none() {
            session.after_drag = false;
            session.stale = true;
        }
        let making = |generated: bool| session.jobs.iter().any(|j| j.generated == generated);
        let due = (session.scene.is_none() && !making(false) && !session.failed)
            || (session.stale
                && session
                    .last_build
                    .is_none_or(|t| t.elapsed() > Duration::from_millis(150)));
        let due_generated = split
            && session.blocks.drag.is_none()
            && (session.scene_generated.is_none()
                && session.generated_due.is_none()
                && !making(true)
                || session
                    .generated_due
                    .is_some_and(|t| t.elapsed() >= crate::map::GENERATE_AFTER));
        if !due && !due_generated {
            // What waits is built when its time comes: the window wakes for it.
            let throttled = (session.stale && session.scene.is_some())
                .then(|| {
                    session
                        .last_build
                        .map(|t| Duration::from_millis(151).saturating_sub(t.elapsed()))
                })
                .flatten();
            let generating = session.generated_due.filter(|_| split).map(|t| {
                (crate::map::GENERATE_AFTER + Duration::from_millis(1)).saturating_sub(t.elapsed())
            });
            self.wake = [self.wake, throttled, generating]
                .into_iter()
                .flatten()
                .min();
            return;
        }
        let Some(content) = self
            .checker
            .as_ref()
            .and_then(|c| c.content_for(root).cloned())
        else {
            return;
        };
        let Some(map) = &session.map else {
            return;
        };
        let biome = map.biome().to_string();
        let resources = self
            .resources
            .get_or_insert_with(|| Resources::open(self.data.as_deref()));
        let Ok(resources) = resources else {
            session.error = resources.as_ref().err().cloned();
            return;
        };
        // The map's own look: its biome under its atmosphere and overrides (D118), cached
        // by what decides it.
        let environment = map
            .landscape
            .as_ref()
            .and_then(|l| serde_json::to_string(&l.environment).ok())
            .unwrap_or_default();
        // The atmospheres' documents change with every edit of one: the content the look
        // is composed from is part of what decides it.
        let key = format!(
            "map {biome} {environment} {}",
            Arc::as_ptr(&content) as usize
        );
        if !resources.looks.contains_key(&key) {
            resources
                .looks
                .retain(|k, _| !k.starts_with("map ") || k.starts_with(&format!("map {biome} ")));
            let Some(data) = &self.data else { return };
            match canopy_scene::Look::for_map(data, &content, map, None, None) {
                Ok(look) => {
                    resources.looks.insert(key.clone(), look);
                }
                Err(error) => {
                    session.error = Some(error.to_string());
                    return;
                }
            }
        }
        let started = Instant::now();
        // The Patch tool's biome (D169): its soils and detail sets, whatever the view shows.
        session.blocks.patch.biome = Some(Arc::new(resources.looks[&key].biome.clone()));
        // The soils, wall faces and grass kinds the panels paint (D125, D127).
        let layers = crate::previews::Layers::of(&resources.looks[&key].biome);
        session.blocks.grounds = layers.grounds;
        session.blocks.walls = layers.walls;
        session.blocks.grasses = layers.grasses;
        if !session
            .blocks
            .grasses
            .iter()
            .any(|(v, _)| *v == session.blocks.grass)
        {
            session.blocks.grass = 1;
        }
        if session.blocks.palette.biome != biome {
            session.blocks.palette = crate::world::palette::Palette::new(
                &biome,
                &resources.pack,
                &resources.looks[&key],
            );
        }
        session.blocks.palette.set_previews(
            self.package
                .as_ref()
                .ok()
                .map(|p| p.root.join(crate::previews::DIR)),
        );
        // The biomes the map panel's picker offers: the base game's (D194).
        if session.blocks.biomes.is_empty()
            && let Some(data) = &self.data
        {
            for id in content
                .biomes
                .keys()
                .filter(|id| canopy_content::map::BIOMES.contains(&id.as_str()))
            {
                if !resources.looks.contains_key(id)
                    && let Ok(look) = canopy_scene::Look::load(data, id)
                {
                    resources.looks.insert(id.to_string(), look);
                }
                if let Some(look) = resources.looks.get(id) {
                    session
                        .blocks
                        .biomes
                        .push(crate::world::settings::BiomeInfo {
                            id: id.to_string(),
                            name: look.biome.name.clone(),
                            description: look.biome.description.clone().unwrap_or_default(),
                            picture: look
                                .biome
                                .preview
                                .as_ref()
                                .map(|p| format!("{p}/image.png")),
                        });
                }
            }
        }
        // The atmospheres the map panel's picker offers.
        let source = Arc::as_ptr(&content) as usize;
        if session.blocks.atmospheres_source != source {
            session.blocks.atmospheres = crate::atmosphere::infos(&content);
            session.blocks.waters = content
                .landscape
                .iter()
                .filter(|a| a.water.is_some())
                .map(|a| (a.id.to_string(), a.name.clone()))
                .collect();
            session.blocks.atmospheres_source = source;
        }
        // The Scatter brush's sets (D164).
        if session.blocks.scatter.sets_source != source {
            session.blocks.scatter.sets = crate::world::scatter::infos(&content);
            session.blocks.scatter.sets_source = source;
        }
        // The Patch tool's recipes (D169).
        if session.blocks.patch.recipes_source != source {
            session.blocks.patch.recipes = crate::world::patch::recipes(&content);
            session.blocks.patch.recipes_source = source;
        }
        // What Place can put down, from the content of the last passing check.
        if session.blocks.catalog.source != source {
            session.blocks.catalog = crate::world::catalog::Catalog::new(&content);
            session.blocks.catalog.source = source;
        }
        // The package's documents outside the map, when this content came: a change there
        // (a biome, scenery, an atmosphere) makes the worlds again, an edit of the map's
        // own placements does not.
        if session.outside.0 != source {
            let prefix = format!("{root}/");
            let revision = self.store.as_ref().map_or(0, |s| {
                // Biomes count by what they make ([`crate::map::WorldKey`]): a ground
                // layer's numbers and tiles change the terrain in place (D171).
                s.latest_revision(|p| {
                    !p.starts_with(&prefix) && !p.starts_with(crate::ground::BIOMES)
                })
            });
            session.outside = (source, revision);
        }
        let look = &resources.looks[&key];
        // The world shown, or the newest one made; when what it is made from changed, a new
        // one is made: here when it is cheap (the blocks), else on another thread while the
        // old one shows, and not while a drag is under way (its end makes it once).
        let world =
            |generated: bool, view: crate::world::View, session: &mut crate::map::Session| {
                let outside = session.outside.1;
                let (made, shown) = if generated {
                    (
                        session.made_generated.take(),
                        session.scene_generated.as_ref(),
                    )
                } else {
                    (session.made.take(), session.scene.as_ref())
                };
                let fresh = made.is_some();
                let newest = made.or_else(|| shown.map(|s| s.built.clone()));
                if newest
                    .as_ref()
                    .is_some_and(|b| b.key.fits(map_of(session), view, outside, &look.biome))
                {
                    return (newest, fresh);
                }
                let costly = matches!(
                    view,
                    crate::world::View::Generated | crate::world::View::Pathing
                );
                if !costly {
                    let Some(map) = &session.map else {
                        return (newest, fresh);
                    };
                    let key = crate::map::WorldKey::of(map, view, outside, &look.biome);
                    return match crate::map::build_world(
                        map,
                        &content,
                        &resources.pack,
                        look,
                        key,
                        &mut session.blocks.mesh,
                    ) {
                        Ok(mut built) => {
                            session.worlds += 1;
                            built.id = session.worlds;
                            (Some(Arc::new(built)), true)
                        }
                        Err(error) => {
                            session.error = Some(error);
                            (newest, fresh)
                        }
                    };
                }
                if session.blocks.drag.is_some() {
                    session.after_drag = true;
                } else if !session.jobs.iter().any(|j| j.generated == generated) {
                    let key = crate::map::WorldKey::of(map_of(session), view, outside, &look.biome);
                    session.jobs.push(crate::map::WorldJob::start(
                        generated,
                        map_of(session).clone(),
                        content.clone(),
                        resources.pack.clone(),
                        look.clone(),
                        key,
                    ));
                }
                // The newer change follows when the world being made is ready.
                (newest, fresh)
            };
        if due {
            // An edit in the split view: the generated world follows a moment after.
            if split && session.stale && session.scene_generated.is_some() {
                session.generated_due = Some(Instant::now());
            }
            session.failed = false;
            let (built, fresh) = world(false, session.blocks.view, session);
            if let Some(built) = built {
                let scene = crate::map::place(
                    map_of(session),
                    &content,
                    &resources.pack,
                    look,
                    &built,
                    ghost.clone(),
                );
                session.scene = Some(Arc::new(scene));
                session.scene_ghost = ghost.clone();
                session.version += 1;
                if fresh && !split {
                    session.details = None;
                }
                tracing::debug!(ms = started.elapsed().as_millis() as u64, map = %root, "editor: map scene");
            }
            session.stale = false;
            session.last_build = Some(Instant::now());
        }
        if due_generated {
            let (built, fresh) = world(true, crate::world::View::Generated, session);
            if let Some(built) = built {
                let scene = crate::map::place(
                    map_of(session),
                    &content,
                    &resources.pack,
                    look,
                    &built,
                    ghost.clone(),
                );
                session.scene_generated = Some(Arc::new(scene));
                if fresh {
                    session.details = None;
                }
            }
            session.generated_due = None;
        }
    }

    /// The ground the map at `root` asks of its terrain (D171): its biome's layers as the
    /// store holds the biome now, with the outside textures shown in their places.
    fn ground_shot(&mut self, root: &str) -> Option<Arc<crate::ground::Shot>> {
        let biome = self.maps.get(root)?.map.as_ref()?.biome().to_string();
        let path = crate::ground::biome_document(&biome);
        let store = self.store.as_mut()?;
        let revision = store.revision(&path);
        let document = store.get(&path).ok().flatten()?.clone();
        let Some(Ok(resources)) = &self.resources else {
            return None;
        };
        self.ground
            .shot(&path, Some(&document), revision, &resources.pack)
    }

    /// Writes the outside textures the Ground textures window confirmed keeping (D171) as
    /// ground textures of the package, points their layers at them and cooks.
    fn ground_requests(&mut self) {
        for request in std::mem::take(&mut self.ground.requests) {
            match self.keep_ground(&request) {
                Ok(id) => {
                    self.say(format!("Kept as {id}; cooking it into the pack."), false);
                    self.start_cook();
                }
                Err(error) => {
                    self.ground.status = Some((error.clone(), true));
                    self.say(error, true);
                }
            }
        }
    }

    fn keep_ground(&mut self, request: &crate::ground::KeepRequest) -> Result<String, String> {
        let keep = &request.keep;
        let root = self.package.as_ref().map_err(Clone::clone)?.root.clone();
        let document = self
            .store
            .as_mut()
            .ok_or("no package")?
            .get(&keep.biome)
            .map_err(|e| e.to_string())?
            .cloned()
            .ok_or("the biome's document is gone")?;
        let pointer = crate::ground::layers(&document)
            .get(keep.layer)
            .map(|l| l.pointer.clone())
            .ok_or("the layer is gone")?;
        let (albedo, normal) = crate::ground::outside::write_asset(
            &root.join("assets"),
            &keep.name,
            &request.title,
            keep.license.trim(),
            &["outside"],
            crate::ground::outside::Tiles {
                albedo: &request.albedo,
                normal: &request.normal,
                size: request.size,
            },
        )?;
        // The folders appeared on disk: read the libraries again.
        self.structure = None;
        self.reread = None;
        if let Ok(package) = self.package.clone() {
            self.refresh_libraries(&package);
        }
        self.checked = None;
        let set = |field: &str, value: &str| crate::document::Command::Set {
            document: keep.biome.clone(),
            pointer: format!("{pointer}/{field}"),
            value: serde_json::Value::String(value.to_string()),
            at: None,
        };
        self.run(crate::tabs::Edit {
            label: "Keep a ground texture".into(),
            context: Context {
                editor: Kind::Maps,
                document: keep.map.clone(),
                pointer: None,
            },
            commands: vec![set("albedo", &albedo), set("normal", &normal)],
            merge: None,
        });
        self.ground.kept(&keep.biome, keep.layer, &albedo);
        Ok(albedo)
    }

    /// The map package at `root` with its unsaved edits, written to a temporary folder;
    /// none when it has no unsaved edits.
    pub(crate) fn unsaved_map(
        &self,
        root: &str,
        id: &str,
    ) -> Result<Option<std::path::PathBuf>, String> {
        let (Some(store), Ok(package)) = (&self.store, &self.package) else {
            return Ok(None);
        };
        let overlay = store.overlay().below(root);
        if overlay.0.is_empty() {
            return Ok(None);
        }
        let target = std::env::temp_dir()
            .join(format!("canopy-editor-test-{}", std::process::id()))
            .join(format!("{id}.utcm"));
        let _ = std::fs::remove_dir_all(&target);
        let source = package.root.join(root);
        crate::map::write_overlaid(&source, &overlay, &target).map_err(|e| e.to_string())?;
        Ok(Some(target))
    }

    /// Loads the map at `root` into its session when the store changed since (an undo,
    /// MCP, a file on disk), unless the session made that change itself.
    fn load_map(&mut self, root: &str) {
        let (Some(store), Ok(package)) = (&self.store, &self.package) else {
            return;
        };
        let generation = store.generation();
        let session = self
            .maps
            .entry(root.to_string())
            .or_insert_with(|| crate::map::Session::new(root));
        if session.loaded_at != Some(generation) && session.blocks.drag.is_none() {
            // Nothing of this map changed since it loaded (an edit elsewhere: its
            // campaign's tech, another document).
            let prefix = format!("{root}/");
            let untouched = session.map.is_some()
                && session
                    .loaded_at
                    .is_some_and(|at| store.latest_revision(|p| p.starts_with(&prefix)) <= at);
            // Its ground details alone changed (a stroke undone, MCP): they are laid
            // again on the world as it stands.
            let details_only = session.map.is_some()
                && session.loaded_at.is_some_and(|at| {
                    let details = format!("/{}", canopy_content::map::package::DETAILS_FILE);
                    store.latest_revision(|p| p.starts_with(&prefix) && !p.ends_with(&details))
                        <= at
                });
            if untouched || (std::mem::take(&mut session.own) && session.map.is_some()) {
                session.loaded_at = Some(generation);
            } else {
                let _span = tracing::info_span!("load_map").entered();
                let overlay = Arc::new(store.overlay().below(root));
                let loaded = Package::open_overlaid(&package.root.join(root), Some(overlay))
                    .map_err(|e| e.to_string())
                    .and_then(|p| {
                        canopy_content::map::package::load_package(&p).map_err(|e| e.to_string())
                    });
                match loaded {
                    Ok(map) => {
                        // A base's decal is a ground detail under its hall spot (D167): a
                        // base moved, turned or given another decal lays the details again
                        // (its world, which bases do not decide, stays).
                        let decals = |m: &canopy_content::map::UtcMap| {
                            m.bases
                                .iter()
                                .filter_map(|b| b.decal_detail())
                                .collect::<Vec<_>>()
                        };
                        let decals_moved = session
                            .map
                            .as_ref()
                            .is_some_and(|old| decals(old) != decals(&map));
                        if session.map.is_none() {
                            session.camera = crate::map::Camera::over(map.size);
                            if let Some(start) = map.player_starts.first() {
                                session.camera.focus = [start.x as f32, start.z as f32];
                                session.camera.distance = 140.0;
                            }
                        }
                        session.map = Some(map);
                        session.error = None;
                        if details_only || decals_moved {
                            session.refresh_details();
                        }
                        if !details_only {
                            session.stale = true;
                        }
                    }
                    Err(error) => session.error = Some(error),
                }
                session.loaded_at = Some(generation);
            }
        }
    }

    /// The ids of assets nothing names: no document of the package (other than the asset
    /// itself), nor the repository's `config/` or code.
    pub(crate) fn unused_assets(&mut self) -> std::collections::BTreeSet<String> {
        let generation = self.store.as_ref().map_or(0, Store::generation);
        if let Some((g, unused)) = &self.unused
            && *g == generation
        {
            return unused.clone();
        }
        if self.outside.is_none() {
            let mut text = String::new();
            if let Some(data) = &self.data {
                for dir in ["config", "crates", "game/src"] {
                    collect_text(&data.join(dir), &mut text);
                }
            }
            // Documents the libraries do not list (biomes, rules files), as saved; the
            // assets' own folders are left out, so an asset does not name itself.
            if let Ok(package) = &self.package
                && let Ok(entries) = std::fs::read_dir(&package.root)
            {
                for entry in entries.flatten() {
                    if entry.file_name() != "assets" && entry.file_name() != "maps" {
                        collect_text(&entry.path(), &mut text);
                    }
                }
            }
            self.outside = Some(text);
        }
        let assets: Vec<(String, String)> = self
            .workspaces
            .get(&Kind::Assets)
            .map(|w| {
                let mut elements = Vec::new();
                w.library
                    .nodes
                    .iter()
                    .for_each(|n| n.elements(&mut elements));
                elements
                    .into_iter()
                    .filter(|e| e.document.starts_with("assets/"))
                    .map(|e| (e.id.clone(), e.document.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let mut named = std::collections::BTreeSet::new();
        let documents = self.all_documents();
        if let Some(store) = &mut self.store {
            for document in &documents {
                let own = assets.iter().any(|(_, d)| d == document);
                if let Ok(Some(value)) = store.get(document) {
                    strings(value, own, &mut named);
                }
            }
        }
        let outside = self.outside.as_deref().unwrap_or_default();
        let unused: std::collections::BTreeSet<String> = assets
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| {
                // Code that forms ids from a pattern (`asset.interface.campaign.{race}`).
                let pattern = id.rsplit_once('.').map(|(head, _)| format!("{head}.{{"));
                !named.contains(id)
                    && !outside.contains(id.as_str())
                    && !pattern.is_some_and(|p| outside.contains(&p))
            })
            .collect();
        self.unused = Some((generation, unused.clone()));
        unused
    }

    /// The cooked pack the viewports draw from, opened on first use.
    fn pack(&mut self) -> Result<Arc<canopy_assets::Pack>, String> {
        let resources = self.resources.get_or_insert_with(|| {
            let data = self.data.as_ref().ok_or("no data folder")?;
            let path =
                canopy_assets::find_pack(data).ok_or("no cooked asset pack (run `just cook`)")?;
            let pack = canopy_assets::Pack::open(&path).map_err(|e| e.to_string())?;
            Ok(Resources {
                pack: Arc::new(pack),
                looks: HashMap::new(),
            })
        });
        resources
            .as_ref()
            .map(|r| r.pack.clone())
            .map_err(Clone::clone)
    }

    /// The animation clips of a model in the pack (name, seconds); a new model starts at
    /// rest.
    fn model_clips(&mut self, model: &str) -> Vec<(String, f32)> {
        if let Some((m, clips)) = &self.clips
            && m == model
        {
            return clips.clone();
        }
        let clips: Vec<(String, f32)> = self
            .pack()
            .map(|pack| {
                canopy_scene::models::ModelInfo::read(&pack, model)
                    .clips
                    .iter()
                    .map(|c| (c.name.clone(), c.duration))
                    .collect()
            })
            .unwrap_or_default();
        self.clip = None;
        self.clips = Some((model.to_string(), clips.clone()));
        clips
    }

    /// The package with the unsaved documents laid over it.
    fn overlaid(&self, package: &Package) -> Package {
        match &self.store {
            Some(store) => package
                .clone()
                .with_overlay(Arc::new(store.document_overlay())),
            None => package.clone(),
        }
    }

    /// Reads every editor's library (with unsaved new and deleted documents) when the
    /// documents that exist changed, and gathers every element id.
    fn refresh_libraries(&mut self, package: &Package) {
        let structure = self.store.as_ref().map(|s| {
            (
                s.structure(),
                s.latest_revision(crate::campaign::lists_maps),
            )
        });
        if self.structure == structure && self.workspaces.len() == KINDS.len() {
            return;
        }
        // Only files on disk changed (a save): the libraries they belong to are read again,
        // and those with unsaved documents (they show through the overlay), now or at the
        // last read.
        let dirty = |store: &Option<Store>| {
            let mut kinds = Vec::new();
            let all = store
                .as_ref()
                .is_some_and(|s| libraries_of(s.dirty().into_iter(), &mut kinds));
            (!all).then_some(kinds)
        };
        let only = self
            .reread
            .take()
            .filter(|_| self.read_at == structure && self.workspaces.len() == KINDS.len())
            .and_then(|mut kinds| {
                for more in [dirty(&self.store), self.dirty_at_read.clone()] {
                    for kind in more? {
                        if !kinds.contains(&kind) {
                            kinds.push(kind);
                        }
                    }
                }
                Some(kinds)
            });
        self.dirty_at_read = dirty(&self.store);
        self.structure = structure;
        self.read_at = structure;
        let _span = tracing::info_span!("refresh_libraries").entered();
        let overlaid = self.overlaid(package);
        let data = self.data.clone();
        for kind in KINDS {
            if only.as_ref().is_some_and(|kinds| !kinds.contains(&kind)) {
                continue;
            }
            match self.workspaces.get_mut(&kind) {
                Some(workspace) => {
                    workspace.library = Library::read(&overlaid, kind, self.data.as_deref())
                }
                None => {
                    self.workspaces
                        .insert(kind, Workspace::read(&overlaid, kind, data.as_deref()));
                }
            }
        }
        let mut index = std::collections::BTreeMap::new();
        // Lab scenarios are no content: they stay out of the id pickers.
        for (_, workspace) in self.workspaces.iter().filter(|(k, _)| **k != Kind::Lab) {
            let mut elements = Vec::new();
            workspace
                .library
                .nodes
                .iter()
                .for_each(|n| n.elements(&mut elements));
            for e in elements {
                index.insert(
                    e.id.clone(),
                    crate::overview::Entry {
                        name: e.name.clone(),
                        document: e.document.clone(),
                    },
                );
            }
        }
        self.ids = index.keys().cloned().collect();
        self.index = index;
    }

    /// Every document the libraries list, and each map's scenery.
    fn all_documents(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (kind, workspace) in &self.workspaces {
            let mut elements = Vec::new();
            workspace
                .library
                .nodes
                .iter()
                .for_each(|n| n.elements(&mut elements));
            for element in elements {
                out.push(element.document.clone());
                if *kind == Kind::Maps {
                    out.push(format!("{}/scenery.json", element.path));
                }
            }
        }
        // The text library names elements by id (D96), so a rename carries its keys.
        if let Some(store) = &self.store {
            out.extend(store.text_documents(crate::text::LANGUAGE));
        }
        out.sort();
        out.dedup();
        out
    }

    /// The id of the element `document` holds (its `id`, else its library entry's).
    fn id_of(&mut self, document: &str) -> String {
        let from_value = self
            .store
            .as_mut()
            .and_then(|s| s.get(document).ok().flatten())
            .and_then(|v| v.get("id"))
            .and_then(Value::as_str)
            .map(str::to_string);
        from_value.unwrap_or_else(|| {
            Kind::of_document(document)
                .and_then(|k| self.workspaces.get(&k))
                .map(|w| w.element(document).id)
                .unwrap_or_default()
        })
    }

    /// Every use of the id held by `document`, across the package (cached per change).
    fn uses_of(&mut self, document: &str) -> Vec<Use> {
        // A map's edits of its own package (its placements, curves, scenery) never use its
        // id elsewhere: looking again after each would cost a tenth of a second a stroke.
        let own = crate::map::root_of(document).map(|root| format!("{root}/"));
        let generation = self.store.as_ref().map_or(0, |s| {
            s.latest_revision(|p| {
                !crate::document::is_grid(p) && own.as_deref().is_none_or(|o| !p.starts_with(o))
            })
        });
        if let Some((cached, at, uses)) = &self.uses
            && cached == document
            && *at == generation
        {
            return uses.clone();
        }
        let _span = tracing::info_span!("uses_of").entered();
        let id = self.id_of(document);
        let uses = if id.is_empty() {
            Vec::new()
        } else {
            self.find_uses(&id)
        };
        self.uses = Some((document.to_string(), generation, uses.clone()));
        uses
    }

    /// Follows a link to the element `id`, remembering where it came from.
    pub(crate) fn open_id(&mut self, id: &str) {
        let Some(document) = self.index.get(id).map(|e| e.document.clone()) else {
            return;
        };
        if let Some(here) = self.active_document() {
            self.back.push((self.current, here));
        }
        self.forward.clear();
        self.reveal_document(&document);
    }

    /// Back (or forward, `ahead`) along the trail of links.
    fn travel(&mut self, ahead: bool) {
        let (from, to) = if ahead {
            (&mut self.forward, &mut self.back)
        } else {
            (&mut self.back, &mut self.forward)
        };
        let Some((editor, document)) = from.pop() else {
            return;
        };
        if let Some(here) = self.workspaces.get_mut(&self.current).and_then(|w| {
            w.dock
                .main_surface_mut()
                .find_active_focused()
                .map(|(_, d)| d.document.clone())
        }) {
            to.push((self.current, here));
        }
        self.reveal(&Context {
            editor,
            document,
            pointer: None,
        });
    }

    /// The lab session of `document`, once its tab has shown (captures).
    pub(crate) fn lab_session(&mut self, document: &str) -> Option<&mut crate::lab::Session> {
        self.labs.get_mut(document)
    }

    pub(crate) fn reveal_document(&mut self, document: &str) {
        if let Some(editor) = Kind::of_document(document) {
            self.reveal(&Context {
                editor,
                document: document.to_string(),
                pointer: None,
            });
        }
    }

    /// Writes a new lab scenario (two groups facing each other) beside the package and
    /// opens it.
    fn new_lab(&mut self) {
        let (Some(data), Some(content)) = (
            self.data.clone(),
            self.checker.as_ref().and_then(|c| c.content().cloned()),
        ) else {
            self.say(
                "The lab needs the game's data and a passing check.".into(),
                true,
            );
            return;
        };
        let name = "New scenario";
        let id = crate::lab::new_id(&data, name);
        let lab = crate::lab::starter(name, &content);
        let path = data
            .join(canopy_content::lab::LABS_FOLDER)
            .join(format!("{id}{}", canopy_content::lab::EXTENSION));
        match canopy_content::lab::write(&path, &lab) {
            Ok(()) => {
                self.structure = None;
                self.reread = None;
                if let Ok(package) = self.package.clone() {
                    self.refresh_libraries(&package);
                }
                self.reveal_document(&crate::lab::document(&id));
            }
            Err(error) => self.say(error, true),
        }
    }

    /// Opens the dialog that creates an element in `kind`'s first collection of files,
    /// next to the open one.
    fn start_create(&mut self, kind: Kind) {
        if kind == Kind::Campaigns {
            self.start_new_campaign();
            return;
        }
        if kind == Kind::Lab {
            self.new_lab();
            return;
        }
        if kind == Kind::Maps {
            let biomes = self
                .package
                .as_ref()
                .ok()
                .and_then(|p| p.entries("landscape/biomes").ok())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|(name, dir)| {
                    (!dir)
                        .then_some(name)?
                        .strip_suffix(".json")
                        .map(str::to_string)
                })
                .filter(|id| canopy_content::map::BIOMES.contains(&id.as_str()))
                .collect::<Vec<_>>();
            self.dialog = Some(Dialog::NewMap {
                group: "skirmish".into(),
                id: String::new(),
                name: String::new(),
                size: 512,
                biome: biomes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| canopy_content::map::BIOMES[0].into()),
                biomes,
            });
            return;
        }
        let Some(section) = kind
            .sections()
            .iter()
            .position(|(_, c)| c.form == Storage::Files)
        else {
            return;
        };
        let dir = kind.sections()[section].1.dir;
        let folder = self
            .active_document()
            .and_then(|d| {
                d.strip_prefix(&format!("{dir}/"))
                    .and_then(|rest| rest.rsplit_once('/'))
                    .map(|(folder, _)| folder.to_string())
            })
            .unwrap_or_default();
        self.dialog = Some(Dialog::Create {
            kind,
            section,
            folder,
            id: String::new(),
        });
    }

    /// The rename, delete and create dialogs.
    fn element_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        // What the dialog decided: keep it open, close it, or run a step.
        enum Outcome {
            Open,
            Close,
            Run(Edit),
            Reveal(String),
            Fail(String),
            Import(crate::assets::Import),
            Starcraft(String, String, String),
        }
        let mut outcome = Outcome::Open;
        let uses = match &dialog {
            Dialog::Rename { document, .. } | Dialog::Delete { document, .. } => {
                self.uses_of(&document.clone())
            }
            Dialog::Create { .. }
            | Dialog::NewCampaign { .. }
            | Dialog::NewMap { .. }
            | Dialog::Import { .. }
            | Dialog::ImportStarcraft { .. } => Vec::new(),
        };
        let content = self.checker.as_ref().and_then(|c| c.content().cloned());
        let base_version = self
            .package
            .as_ref()
            .map(|p| p.manifest.version.to_string())
            .unwrap_or_default();
        let ids = self.ids.clone();
        let exists = |store: &mut Option<Store>, path: &str| {
            store
                .as_mut()
                .is_some_and(|s| matches!(s.get(path), Ok(Some(_)) | Err(_)))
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
        let store = &mut self.store;
        let response = modal.show(ctx, |ui| {
            ui.set_width(420.0);
            match &mut dialog {
                Dialog::Rename { document, old, new } => {
                    ui.label(RichText::new("Rename id").size(14.0).color(TEXT));
                    ui.label(RichText::new(old.as_str()).monospace().color(SOFT));
                    ui.add_space(6.0);
                    ui.add(TextEdit::singleline(new).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                    let valid = canopy_content::Id::new(new.as_str());
                    let problem = if new == old {
                        Some("Type the new id.".to_string())
                    } else if let Err(e) = valid {
                        Some(e)
                    } else if ids.binary_search(new).is_ok() {
                        Some("Another element has this id.".into())
                    } else {
                        None
                    };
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
                        if ui.add_enabled(problem.is_none(), primary("Rename")).clicked() {
                            let values = |d: &str| {
                                store.as_mut().and_then(|s| s.get(d).ok().flatten().cloned())
                            };
                            let commands = references::rename(&uses, new, values);
                            outcome = Outcome::Run(Edit {
                                label: format!("Rename {old} to {new}"),
                                context: Context {
                                    editor: Kind::of_document(document).unwrap_or(Kind::Units),
                                    document: document.clone(),
                                    pointer: Some("/id".into()),
                                },
                                commands,
                                merge: None,
                            });
                        }
                        if ui.button("Cancel").clicked() {
                            outcome = Outcome::Close;
                        }
                    });
                }
                Dialog::Delete { document, id } => {
                    // The element's own entries in the text library (its name and
                    // description, D96) are not uses: they go with it.
                    let own_text: Vec<&Use> = uses
                        .iter()
                        .filter(|u| u.key && u.around.is_some() && u.document != *document)
                        .collect();
                    let elsewhere: Vec<&Use> = uses
                        .iter()
                        .filter(|u| u.document != *document && !(u.key && u.around.is_some()))
                        .collect();
                    if elsewhere.is_empty() {
                        ui.label(RichText::new(format!("Delete {id}?")).size(14.0).color(TEXT));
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
                                outcome = Outcome::Run(Edit {
                                    label: format!("Delete {id}"),
                                    context: Context {
                                        editor: Kind::of_document(document).unwrap_or(Kind::Units),
                                        document: document.clone(),
                                        pointer: None,
                                    },
                                    commands: own_text
                                        .iter()
                                        .map(|u| Command::Remove {
                                            document: u.document.clone(),
                                            pointer: u.pointer.clone(),
                                        })
                                        .chain([Command::Delete {
                                            document: document.clone(),
                                        }])
                                        .collect(),
                                    merge: None,
                                });
                            }
                            if ui.button("Cancel").clicked() {
                                outcome = Outcome::Close;
                            }
                        });
                    } else {
                        ui.label(RichText::new(format!("{id} is still used")).size(14.0).color(TEXT));
                        ui.label(
                            RichText::new("Remove these uses first; then it can be deleted.").color(MUTED),
                        );
                        ui.add_space(6.0);
                        for u in elsewhere.iter().take(12) {
                            let text = format!("{} · {}", u.document, u.pointer);
                            let label = egui::Label::new(RichText::new(text).monospace().color(SOFT).size(11.0))
                                .truncate()
                                .sense(Sense::click());
                            if ui.add(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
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
                }
                Dialog::Import { source, id, name, kind, folder } => {
                    ui.label(RichText::new("Import art").size(14.0).color(TEXT));
                    ui.label(
                        RichText::new("A glTF binary (.glb) becomes a model, a PNG an icon or texture, in a new folder under assets/. It is written at once; cook to see it in the viewport.")
                            .color(MUTED)
                            .size(11.0),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new("File").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(source).font(egui::TextStyle::Monospace).hint_text("/path/to/model.glb").desired_width(f32::INFINITY));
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
                        let group = if kinds.first() == Some(&"icon") { "icons" } else { "models" };
                        *id = format!("asset.{group}.{stem}");
                        *folder = format!("{group}/{stem}");
                    }
                    ui.label(RichText::new("Id").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(id).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                    ui.label(RichText::new("Name").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(name).hint_text(stem.replace('-', " ")).desired_width(f32::INFINITY));
                    ui.label(RichText::new("Folder below assets/").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(folder).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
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
                        if ui.add_enabled(problem.is_none(), primary("Import")).clicked() {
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
                }
                Dialog::ImportStarcraft { source, found, id, folder } => {
                    ui.label(RichText::new("Import a StarCraft II map").size(14.0).color(TEXT));
                    ui.label(
                        RichText::new("A melee map becomes a block map: its cliff levels, ramps and chasms (as deep water), its playable area with a forest border, its starts, bases for its starts and mineral fields and substance deposits for its geysers. Rocks, towers and decoration are left out. One of its cells is two here.")
                            .color(MUTED)
                            .size(11.0),
                    );
                    ui.add_space(6.0);
                    let maps = found.get_or_insert_with(crate::starcraft::find);
                    if !maps.is_empty() {
                        ui.label(RichText::new(format!("On this machine ({})", maps.len())).color(MUTED).size(11.0));
                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            for map in maps.iter() {
                                let path = map.file.to_string_lossy().into_owned();
                                let on = *source == path;
                                if ui
                                    .selectable_label(on, format!("{}  ·  {} players", map.name, map.players))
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
                    ui.add(TextEdit::singleline(source).font(egui::TextStyle::Monospace).hint_text("/path/to/Map.SC2Map").desired_width(f32::INFINITY));
                    let path = std::path::PathBuf::from(source.trim());
                    ui.label(RichText::new("Id").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(id).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                    ui.label(RichText::new("Folder under maps/").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(folder).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                    let problem = if !path.is_file() {
                        Some("Choose a StarCraft II map.".to_string())
                    } else if let Err(e) = canopy_content::Id::new(id.as_str()) {
                        Some(e)
                    } else if exists(store, &format!("maps/{}/{id}.utcm/map.json", folder.trim_matches('/'))) {
                        Some("A map with this id is there already.".into())
                    } else {
                        None
                    };
                    if let Some(problem) = &problem {
                        ui.label(RichText::new(problem).color(FAINT).size(11.0));
                    }
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled(problem.is_none(), primary("Import")).clicked() {
                            outcome = Outcome::Starcraft(source.trim().to_string(), id.clone(), folder.trim_matches('/').to_string());
                        }
                        if ui.button("Cancel").clicked() {
                            outcome = Outcome::Close;
                        }
                    });
                }
                Dialog::NewCampaign { id, name, race, races } => {
                    let root = format!("{}/{id}.utcc", crate::campaign::DIR);
                    let taken = exists(store, &crate::campaign::document(&root));
                    match campaigns::new_campaign_dialog(ui, id, name, race, races, taken, &base_version) {
                        campaigns::Answer::Run(edit) => outcome = Outcome::Run(edit),
                        campaigns::Answer::Close => outcome = Outcome::Close,
                        campaigns::Answer::Open => {}
                    }
                }
                Dialog::NewMap { group, id, name, size, biome, biomes } => {
                    ui.label(RichText::new("New map").size(14.0).color(TEXT));
                    ui.add_space(6.0);
                    ui.label(RichText::new("Id").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(id).font(egui::TextStyle::Monospace).hint_text("amber-falls").desired_width(f32::INFINITY));
                    ui.label(RichText::new("Name").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(name).hint_text("Amber Falls").desired_width(f32::INFINITY));
                    ui.label(RichText::new("Folder").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(group).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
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
                        if ui.add_enabled(problem.is_none(), primary("Create")).clicked() {
                            let title = if name.trim().is_empty() { id.clone() } else { name.trim().to_string() };
                            if let Some(content) = &content {
                                match crate::map::new_map(content, &base_version, group.trim_matches('/'), id, &title, *size, biome) {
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
                }
                Dialog::Create { kind, section, folder, id } => {
                    ui.label(RichText::new(format!("New in {}", kind.name())).size(14.0).color(TEXT));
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
                    ui.add(TextEdit::singleline(id).font(egui::TextStyle::Monospace).hint_text("unit.ants.scout").desired_width(f32::INFINITY));
                    ui.label(RichText::new("Folder").color(MUTED).size(11.0));
                    ui.add(TextEdit::singleline(folder).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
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
                        if ui.add_enabled(problem.is_none(), primary("Create")).clicked() {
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
                }
            }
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

    /// Takes in files changed on disk: documents reload or become conflicts, and the
    /// libraries that list them are read again.
    fn follow_disk(&mut self) {
        let Some(mut changed) = self.watch.as_mut().map(Watch::changed) else {
            return;
        };
        if let Some(labs) = &mut self.lab_watch {
            changed.extend(labs.changed());
        }
        if changed.is_empty() {
            return;
        }
        let Ok(package) = &self.package else {
            return;
        };
        // What is on disk changed, so the last check is out of date.
        self.checked = None;
        let mut unreadable = None;
        if let Some(store) = &mut self.store {
            for document in &changed {
                if let Outside::Unreadable(message) = store.outside_change(document) {
                    unreadable = Some(message);
                }
                // A grid the store does not hold is read from disk: an open map with it
                // loads again.
                if crate::document::is_grid(document)
                    && !store.holds_grid(document)
                    && let Some(map) = crate::map::map_document_of(document)
                    && let Some(root) = crate::map::root_of(&map)
                    && let Some(session) = self.maps.get_mut(root)
                {
                    session.loaded_at = None;
                    session.own = false;
                }
            }
        }
        // Files may have come or gone: read their libraries again. The text library names
        // elements of every editor, and campaigns order the Maps library's missions.
        // (A pending read of them all stays one.)
        let pending_all = self.structure.is_none() && self.reread.is_none();
        let mut kinds = self.reread.take().unwrap_or_default();
        let all = libraries_of(changed.iter().map(String::as_str), &mut kinds) || pending_all;
        self.reread = (!all).then_some(kinds);
        self.structure = None;
        let _ = package;
        if let Some(message) = unreadable {
            self.say(format!("Not valid JSON on disk: {message}"), true);
        }
    }

    /// Asks which version wins for a document changed on disk while it had unsaved edits.
    fn conflict_dialog(&mut self, ctx: &egui::Context) {
        let Some(document) = self
            .store
            .as_ref()
            .and_then(|s| s.conflicts().first().map(|d| d.to_string()))
        else {
            return;
        };
        let mut answer = None;
        egui::Modal::new(Id::new("conflict"))
            .backdrop_color(egui::Color32::from_black_alpha(150))
            .frame(
                Frame::new()
                    .fill(RAISED)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                ui.set_width(400.0);
                ui.label(RichText::new("Changed on disk").size(14.0).color(TEXT));
                ui.add_space(4.0);
                ui.label(RichText::new(&document).monospace().color(SOFT));
                ui.label(
                    RichText::new(
                        "The file changed while it had unsaved edits here. Keeping your edits overwrites the file on the next save; taking the file's version drops your edits to it.",
                    )
                    .color(MUTED),
                );
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Keep my edits")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Take the file's version").clicked() {
                        answer = Some(false);
                    }
                });
            });
        if let (Some(keep_mine), Some(store)) = (answer, &mut self.store) {
            store.resolve(&document, keep_mine);
        }
    }

    /// Asks for a check when the documents changed since the last one.
    fn check(&mut self) {
        let (Some(store), Some(checker)) = (&self.store, &mut self.checker) else {
            return;
        };
        let generation = store.generation();
        if self.checked != Some(generation) {
            self.checked = Some(generation);
            // Maps with unsaved changes are checked too (their grids ride in the overlay).
            let mut maps: Vec<String> = store
                .dirty()
                .iter()
                .filter_map(|d| d.find(".utcm/").map(|i| d[..i + 5].to_string()))
                .collect();
            // Open maps too: one with game data of its own (D198) is shown with it.
            maps.extend(self.maps.keys().cloned());
            maps.sort();
            maps.dedup();
            let overlay = if maps.is_empty() {
                store.document_overlay()
            } else {
                store.overlay()
            };
            checker.request(generation, overlay, maps);
        }
    }

    /// The problems the last check found, if one finished.
    fn problem_count(&self) -> Option<usize> {
        let report = self.checker.as_ref()?.report()?;
        Some(report.problems.iter().filter(|p| !p.warning).count())
    }

    /// The warnings the last check found (the campaign check's).
    fn warning_count(&self) -> usize {
        self.checker
            .as_ref()
            .and_then(|c| c.report())
            .map_or(0, |r| r.problems.iter().filter(|p| p.warning).count())
    }

    /// The status bar with the check's outcome, and the problems list when open.
    fn problems(&mut self, ui: &mut Ui) {
        let Some(checker) = &self.checker else {
            return;
        };
        let report = checker.report().cloned();
        let busy = checker.busy()
            || report
                .as_ref()
                .is_some_and(|r| Some(r.generation) != self.checked);
        let count = report
            .as_ref()
            .map(|r| r.problems.iter().filter(|p| !p.warning).count());
        let warnings = self.warning_count();
        let mut toggle = false;
        egui::Panel::bottom("status")
            .exact_size(28.0)
            .resizable(false)
            .show_separator_line(true)
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(12, 0)))
            .show(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let dot = |ui: &mut Ui, color| {
                        let (rect, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                        ui.painter().circle_filled(rect.center(), 3.0, color);
                    };
                    match count {
                        None => {
                            ui.label(
                                RichText::new("Checking the package…")
                                    .color(FAINT)
                                    .size(11.0),
                            );
                        }
                        Some(0) => {
                            dot(ui, LIVE);
                            ui.label(RichText::new("No problems").color(MUTED).size(11.0));
                        }
                        Some(n) => {
                            dot(ui, ERROR);
                            let text = if n == 1 {
                                "1 problem".into()
                            } else {
                                format!("{n} problems")
                            };
                            let label =
                                egui::Label::new(RichText::new(text).color(SOFT).size(11.0))
                                    .sense(Sense::click());
                            toggle = ui
                                .add(label)
                                .on_hover_text("Show or hide the problems")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked();
                        }
                    }
                    if warnings > 0 && count.is_some() {
                        dot(ui, DIRTY);
                        let text = if warnings == 1 {
                            "1 warning".into()
                        } else {
                            format!("{warnings} warnings")
                        };
                        let label = egui::Label::new(RichText::new(text).color(SOFT).size(11.0))
                            .sense(Sense::click());
                        toggle |= ui
                            .add(label)
                            .on_hover_text("Show or hide the problems and warnings (campaigns: art, tech, heroes, variables)")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked();
                    }
                    if busy && count.is_some() {
                        ui.label(RichText::new("· checking…").color(FAINT).size(11.0));
                    }
                    if let Some(report) = &report {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("Checked in {:.0} ms", report.ms))
                                    .color(FAINT)
                                    .size(11.0),
                            );
                        });
                    }
                });
            });
        if toggle {
            self.problems_open = !self.problems_open;
        }
        let Some(report) = report.filter(|r| self.problems_open && !r.problems.is_empty()) else {
            return;
        };
        let mut reveal = None;
        egui::Panel::bottom("problems")
            .resizable(true)
            .default_size(180.0)
            .size_range(80.0..=480.0)
            .show_separator_line(true)
            .frame(
                Frame::new()
                    .fill(SUNK)
                    .inner_margin(Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for problem in &report.problems {
                            let mut job = egui::text::LayoutJob::default();
                            let mono = egui::FontId::monospace(11.0);
                            let place = if problem.location.is_empty() {
                                problem.file.clone()
                            } else {
                                format!("{} · {}", problem.file, problem.location)
                            };
                            if problem.warning {
                                job.append(
                                    "warning  ",
                                    0.0,
                                    egui::TextFormat::simple(
                                        egui::FontId::proportional(11.0),
                                        DIRTY,
                                    ),
                                );
                            }
                            job.append(&place, 0.0, egui::TextFormat::simple(mono, FAINT));
                            job.append(
                                &format!("  {}", problem.message),
                                0.0,
                                egui::TextFormat::simple(egui::FontId::proportional(12.0), SOFT),
                            );
                            let label = egui::Label::new(job).truncate();
                            let response = match &problem.document {
                                Some(_) => ui
                                    .add(label.sense(Sense::click()))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand),
                                None => ui.add(label),
                            };
                            if response.clicked() {
                                reveal = problem.document.clone();
                            }
                        }
                    });
            });
        if let Some(document) = reveal
            && let Some(editor) = Kind::of_document(&document)
        {
            self.reveal(&Context {
                editor,
                document,
                pointer: None,
            });
        }
    }

    /// Saves, or asks first when the last check found problems.
    fn request_save(&mut self) {
        if self.store.as_ref().is_none_or(|s| s.dirty().is_empty()) {
            return;
        }
        if self.problem_count().unwrap_or(0) > 0 {
            self.confirm_save = true;
        } else {
            self.save();
        }
    }

    fn save_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_save {
            return;
        }
        let count = self.problem_count().unwrap_or(0);
        let mut answer = None;
        let response = egui::Modal::new(Id::new("save-with-problems"))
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
                ui.label(RichText::new("The package has problems").size(14.0).color(TEXT));
                ui.add_space(4.0);
                let what = if count == 1 { "1 problem".to_string() } else { format!("{count} problems") };
                ui.label(
                    RichText::new(format!(
                        "The check found {what}. The game will not load the package until they are fixed. Save anyway?"
                    ))
                    .color(MUTED),
                );
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Save anyway")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
        if response.should_close() && answer.is_none() {
            answer = Some(false);
        }
        if let Some(save) = answer {
            self.confirm_save = false;
            if save {
                self.save();
            }
        }
    }

    /// The document of the current editor's focused tab.
    pub fn active_document(&mut self) -> Option<String> {
        self.workspaces
            .get_mut(&self.current)?
            .dock
            .main_surface_mut()
            .find_active_focused()
            .map(|(_, d)| d.document.clone())
    }

    /// Opens the focused document's form or JSON modal, or closes it (captures).
    pub fn show_sheet(&mut self, sheet: Option<tabs::Sheet>) {
        if let Some(workspace) = self.workspaces.get_mut(&self.current)
            && let Some((_, doc)) = workspace.dock.main_surface_mut().find_active_focused()
        {
            doc.show_sheet(sheet);
        }
    }

    /// Opens ability `id` on its stage (captures).
    pub fn open_stage(&mut self, id: &str) {
        self.open_id(id);
        if let Some(workspace) = self.workspaces.get_mut(&self.current)
            && let Some((_, doc)) = workspace.dock.main_surface_mut().find_active_focused()
        {
            doc.show_stage();
        }
    }

    /// Shows the focused effect's graph view (captures).
    pub fn show_graph(&mut self) {
        if let Some(workspace) = self.workspaces.get_mut(&self.current)
            && let Some((_, doc)) = workspace.dock.main_surface_mut().find_active_focused()
        {
            doc.show_graph();
        }
    }

    /// Asks the open ability's stage for `command` at its next frame (captures).
    pub fn stage(&mut self, command: crate::encounter::Command) {
        let Some(document) = self.active_document() else {
            return;
        };
        let id = self
            .index
            .iter()
            .find(|(_, e)| e.document == document)
            .map(|(id, _)| id.clone())
            .unwrap_or_default();
        self.encounters
            .entry(document)
            .or_insert_with(|| crate::encounter::Session::new(&id))
            .queue(command);
    }

    /// Runs `commands` as one step whose context is the current editor and the first
    /// command's document.
    pub fn run_step(&mut self, label: &str, commands: Vec<Command>) -> Result<(), String> {
        let store = self.store.as_mut().ok_or("no package")?;
        let document = commands
            .first()
            .map(|c| c.document().to_string())
            .unwrap_or_default();
        let context = Context {
            editor: self.current,
            document,
            pointer: None,
        };
        store
            .run(label, context, commands)
            .map_err(|e| e.to_string())
    }

    fn run(&mut self, edit: Edit) {
        let Some(store) = &mut self.store else {
            return;
        };
        if let Err(error) = store.run_merging(
            &edit.label,
            edit.context,
            edit.commands,
            edit.merge.as_deref(),
        ) {
            self.say(error.to_string(), true);
        }
    }

    fn say(&mut self, text: String, error: bool) {
        if error {
            tracing::warn!(%text, "editor");
        }
        self.notice = Some((text, error, Instant::now()));
    }

    fn undo(&mut self) {
        if let Some(context) = self.store.as_mut().and_then(Store::undo) {
            self.after_history(&context);
        }
    }

    fn redo(&mut self) {
        if let Some(context) = self.store.as_mut().and_then(Store::redo) {
            self.after_history(&context);
        }
    }

    /// After an undo or redo: shows where the step happened, unless it took a document
    /// out of existence (an undone creation), whose tabs close instead.
    fn after_history(&mut self, context: &Context) {
        self.close_vanished_tabs();
        if !self.vanished(&context.document) {
            self.reveal(context);
        }
    }

    /// Whether `document` is gone altogether: the store holds nothing and no file is
    /// left that saving would remove (a deleted document keeps its tab, saying so).
    fn vanished(&mut self, document: &str) -> bool {
        let held = self
            .store
            .as_mut()
            .is_some_and(|s| matches!(s.get(document), Ok(Some(_))));
        if held {
            return false;
        }
        let on_disk = match document.strip_prefix(crate::lab::PREFIX) {
            Some(rest) => self
                .data
                .as_ref()
                .is_some_and(|d| d.join(canopy_content::lab::LABS_FOLDER).join(rest).exists()),
            None => self
                .package
                .as_ref()
                .is_ok_and(|p| p.root.join(document).exists()),
        };
        !on_disk
    }

    fn close_vanished_tabs(&mut self) {
        let open: Vec<String> = self
            .workspaces
            .values()
            .flat_map(|w| w.dock.iter_all_tabs().map(|(_, d)| d.document.clone()))
            .collect();
        let gone: Vec<String> = open.into_iter().filter(|d| self.vanished(d)).collect();
        if gone.is_empty() {
            return;
        }
        for workspace in self.workspaces.values_mut() {
            let before = workspace.dock.iter_all_tabs().count();
            workspace.dock.retain_tabs(|d| !gone.contains(&d.document));
            // The closed tab may have been the one in front: bring the last one there, or
            // the editor shows no document at all.
            if workspace.dock.iter_all_tabs().count() != before
                && let Some(path) = workspace.dock.iter_all_tabs().last().map(|(p, _)| p)
            {
                let _ = workspace.dock.set_active_tab(path);
                workspace
                    .dock
                    .set_focused_node_and_surface(path.node_path());
            }
        }
    }

    /// Brings back where a step happened: its editor and its document's tab.
    fn reveal(&mut self, context: &Context) {
        let data = self.data.clone();
        let Ok(package) = &self.package else {
            return;
        };
        self.current = context.editor;
        let workspace = self
            .workspaces
            .entry(context.editor)
            .or_insert_with(|| Workspace::read(package, context.editor, data.as_deref()));
        // A map's other files (its scenery, its grids) open the map.
        let document = crate::map::map_document_of(&context.document)
            .unwrap_or_else(|| context.document.clone());
        let element = workspace.element(&document);
        workspace.open(&element);
        workspace.highlight = context
            .pointer
            .clone()
            .map(|p| (context.document.clone(), p, Instant::now()));
    }

    fn save(&mut self) {
        let Some(store) = &mut self.store else {
            return;
        };
        match store.save() {
            Ok(written) if written.is_empty() => {}
            Ok(written) => {
                let text = match written.as_slice() {
                    [one] => format!("Saved {one}"),
                    many => format!("Saved {} files", many.len()),
                };
                self.say(text, false);
            }
            Err(error) => self.say(format!("Not saved: {error}"), true),
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let save = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
        let redo = KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
        let undo = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
        if ctx.input_mut(|i| i.consume_shortcut(&save)) {
            self.request_save();
        }
        // Cmd+W (Ctrl+W elsewhere) closes the tab in front, asking first when it has
        // unsaved edits, as its × does.
        let close = KeyboardShortcut::new(Modifiers::COMMAND, Key::W);
        if ctx.input_mut(|i| i.consume_shortcut(&close)) {
            self.close_focused_tab();
        }
        let load = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
        if self.current == Kind::Maps && ctx.input_mut(|i| i.consume_shortcut(&load)) {
            self.map_load = true;
        }
        // A focused text field keeps Cmd+Z for its own text.
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&redo)) {
            self.redo();
        } else if ctx.input_mut(|i| i.consume_shortcut(&undo)) {
            self.undo();
        }
    }

    /// Whether the check of the latest edits has not finished yet.
    /// Whether work in flight wants frames until it lands: a check, a cook, pictures being
    /// painted, the assistant's turn, calls waiting for any of them.
    pub fn busy(&self) -> bool {
        let unchecked = self
            .store
            .as_ref()
            .is_some_and(|s| self.checker.is_some() && self.checked != Some(s.generation()));
        unchecked
            || self.checking()
            || self.cooking.is_some()
            || !self.image_jobs.is_empty()
            || !self.waiting.is_empty()
            || !self.encounter_waiting.is_empty()
            || !self.cook_waiting.is_empty()
            || !self.queued_calls.is_empty()
            || self.chat.running.is_some()
            || self.maps.values().any(|s| !s.jobs.is_empty())
    }

    /// Whether something arrived that a frame must take in (MCP calls, files changed on
    /// disk), or work is in flight; cheap enough to ask between frames.
    pub fn wants_frame(&mut self) -> bool {
        self.queued_calls.extend(self.calls.1.try_iter());
        let disk = self.watch.as_mut().is_some_and(Watch::pending)
            | self.lab_watch.as_mut().is_some_and(Watch::pending);
        disk || self.busy()
    }

    /// Whether an open map's world waits to be built again or shown (captures).
    pub fn map_building(&self) -> bool {
        self.maps
            .values()
            .any(|s| s.stale || s.generated_due.is_some() || !s.jobs.is_empty())
    }

    pub fn checking(&self) -> bool {
        self.checker.as_ref().is_some_and(|c| {
            c.busy()
                || c.report()
                    .is_none_or(|r| Some(r.generation) != self.checked)
        })
    }

    /// The data of a check that passed for the latest edits (what Test in game plays).
    fn testable(&self) -> Option<Arc<canopy_content::Content>> {
        (self.problem_count() == Some(0) && !self.checking())
            .then(|| self.checker.as_ref().and_then(|c| c.content().cloned()))
            .flatten()
    }

    pub fn unsaved(&self) -> Vec<String> {
        self.store
            .as_ref()
            .map(|s| s.dirty().iter().map(|d| d.to_string()).collect())
            .unwrap_or_default()
    }

    fn active_map_root(&mut self) -> Option<String> {
        self.active_document()
            .and_then(|d| crate::map::root_of(&d).map(str::to_string))
    }

    /// The block editor's tool by name (captures).
    /// Shows or hides the library (captures).
    pub fn set_library(&mut self, shown: bool) {
        self.library = shown;
    }

    pub fn set_block_tool(&mut self, name: &str) {
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            // `shape:<brush>[:<amount cm>]` picks Shape, its brush and its strength.
            let mut parts = name.split(':');
            let tool = parts.next().unwrap_or(name);
            match crate::world::BlockTool::named(tool) {
                Some(t) => {
                    session.blocks.tool = t;
                    if t == crate::world::BlockTool::Select {
                        session.blocks.category = crate::world::toolbar::Category::Select;
                    }
                }
                // A toolbar category by name (D142): `map`, `debug`, `terrain`…
                None => {
                    use crate::world::toolbar;
                    if let Some(mode) = toolbar::Mode::named(tool) {
                        toolbar::enter_mode(&mut session.blocks, mode);
                        if std::mem::take(&mut session.blocks.restage) {
                            session.stale = true;
                        }
                    } else if let Some(category) = toolbar::Category::named(tool) {
                        toolbar::enter(&mut session.blocks, category);
                    }
                }
            }
            // `lights:budget`, `lights:sun`, `lights:none` (the light layer).
            if tool == "lights" {
                session.blocks.lights.set_options(parts.clone());
            }
            if let Some(brush) = parts.next().and_then(crate::world::sculpt::Brush::named) {
                session.blocks.sculpt.brush = brush;
            }
            if let Some(amount) = parts.next().and_then(|a| a.parse().ok()) {
                session.blocks.sculpt.amount = amount;
            }
        }
    }

    /// Holds curve `id` of `kind` (`outline`, `river`, `hill`) as a click on it would, its
    /// tool picked (captures and the benchmark).
    pub fn hold_curve(&mut self, kind: &str, id: &str) {
        use crate::world::BlockTool;
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            let state = &mut session.blocks;
            let id = Some(id.to_string());
            match kind {
                "outline" => {
                    state.tool = BlockTool::Outline;
                    state.outline.select(id);
                }
                "river" => {
                    state.tool = BlockTool::River;
                    state.river.curve.select(id);
                }
                "hill" => {
                    state.tool = BlockTool::Hill;
                    state.hill.curve.select(id);
                }
                _ => {}
            }
        }
    }

    /// The map view's camera (captures): where it looks, from how far, turned and tilted.
    pub fn set_map_camera(&mut self, focus: [f32; 2], distance: f32, yaw: f32, pitch: f32) {
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            session.blocks.looking = None;
            session.camera.focus = focus;
            session.camera.distance = distance;
            session.camera.yaw = yaw;
            session.camera.pitch = pitch;
            session.stale = true;
        }
    }

    /// Layout's narrow gaps on or off (captures).
    pub fn set_layout_readouts(&mut self, on: bool) {
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            session.blocks.layout.gaps = on;
        }
    }

    /// The open map's size in cells (captures).
    pub fn map_size(&mut self) -> Option<u32> {
        let root = self.active_map_root()?;
        self.maps.get(&root)?.map.as_ref().map(|m| m.size)
    }

    /// Layout's view (captures): the world point at its middle and its points a metre.
    pub fn set_layout_view(&mut self, centre: [f32; 2], scale: f32) {
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            let layout = &mut session.blocks.layout;
            layout.plan = crate::world::layout::Plan { centre, scale };
            layout.fitted = true;
        }
    }

    /// The block editor's symmetry and brush (captures): off, point, x or z.
    pub fn set_block_symmetry(&mut self, symmetry: &str, brush: bool) {
        use crate::world::Symmetry;
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            session.blocks.symmetry = match symmetry {
                "point" => Symmetry::Point,
                "x" => Symmetry::MirrorX,
                "z" => Symmetry::MirrorZ,
                _ => Symmetry::None,
            };
            session.blocks.brush = brush;
            session.blocks.lasso = false;
        }
    }

    /// Opens the block tool's picker on the next frame (captures).
    pub fn open_block_picker(&mut self) {
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            session.blocks.open_picker = true;
        }
    }

    /// Selects the map placement `id` with the Select tool, so the map's panel shows it
    /// (captures).
    pub fn select_placement(&mut self, id: &str) {
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            session.blocks.tool = crate::world::BlockTool::Select;
            session.blocks.category = crate::world::toolbar::Category::Select;
            session.blocks.selection = vec![(crate::map::tools::Picked::Entity, id.to_string())];
        }
    }

    /// What the open map's view shows (captures).
    pub fn map_view(&mut self) -> Option<&'static str> {
        use crate::world::View;
        let root = self.active_map_root()?;
        Some(match self.maps.get(&root)?.blocks.view {
            View::Blocks => "blocks",
            View::Generated => "generated",
            View::Split => "split",
            View::Pathing => "pathing",
            View::Tech => "tech",
        })
    }

    /// What the open map's Select holds: its placements' ids (captures).
    pub fn map_brush(&mut self) -> Option<serde_json::Value> {
        let root = self.active_map_root()?;
        let b = &self.maps.get(&root)?.blocks;
        Some(crate::world::presets::snapshot(b))
    }

    /// What a click of Select would pick where the pointer is, and how many things lie
    /// there (captures).
    pub fn map_hovered(&mut self) -> (Option<String>, usize) {
        self.active_map_root()
            .and_then(|root| self.maps.get(&root))
            .map(|s| {
                (
                    s.blocks.hovered.as_ref().map(|(_, id)| id.clone()),
                    s.blocks.hovered_count,
                )
            })
            .unwrap_or_default()
    }

    /// What a press of the curve tool `kind` (`outline`, `river`, `hill`) would take where
    /// the pointer is: the curve's id and the point under it, if any (captures).
    pub fn curve_hover(&mut self, kind: &str) -> Option<(String, Option<usize>)> {
        let root = self.active_map_root()?;
        let state = &self.maps.get(&root)?.blocks;
        match kind {
            "outline" => state.outline.hover.clone(),
            "river" => state.river.curve.hover.clone(),
            "hill" => state.hill.curve.hover.clone(),
            _ => None,
        }
    }

    /// The curve of `kind` the tool holds, and its point (captures).
    pub fn curve_held(&mut self, kind: &str) -> Option<(String, Option<usize>)> {
        let root = self.active_map_root()?;
        let state = &self.maps.get(&root)?.blocks;
        match kind {
            "outline" => Some((state.outline.selected.clone()?, state.outline.point)),
            "river" => Some((state.river.curve.selected.clone()?, state.river.curve.point)),
            "hill" => Some((state.hill.curve.selected.clone()?, state.hill.curve.point)),
            _ => None,
        }
    }

    pub fn map_selection(&mut self) -> Vec<String> {
        self.active_map_root()
            .and_then(|root| self.maps.get(&root))
            .map(|s| {
                s.blocks
                    .selection
                    .iter()
                    .map(|(_, id)| id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether the ground details the open map's Generated view draws are those its map
    /// lays as it stands now (bases' decals included): `None` without a dressed scene
    /// (captures).
    pub fn map_details_current(&mut self) -> Option<bool> {
        let root = self.active_map_root()?;
        let session = self.maps.get(&root)?;
        if session.blocks.view != crate::world::View::Generated {
            return None;
        }
        let (scene, map) = (session.scene.as_ref()?, session.map.as_ref()?);
        let fresh = canopy_scene::details::of_map(
            map,
            scene.built.standing.as_deref(),
            &scene.light.biome.details,
        );
        let drawn = match &session.details {
            Some((_, details)) => details.as_ref().clone(),
            None => scene.built.world.details.clone(),
        };
        Some(drawn == fresh)
    }

    /// Where world point `point` showed in the open map's view last frame (captures).
    pub fn map_screen_point(&mut self, point: [f32; 3]) -> Option<egui::Pos2> {
        let root = self.active_map_root()?;
        let (view_projection, rect) = self.maps.get(&root)?.blocks.last_view?;
        crate::map::view::project(view_projection, rect, glam::Vec3::from(point))
    }

    /// Shows Place's category and group by name (captures).
    pub fn set_place_group(&mut self, category: &str, group: &str) {
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
            && let Some(c) = session
                .blocks
                .catalog
                .categories
                .iter()
                .position(|c| c.name == category)
        {
            session.blocks.place_category = c;
            session.blocks.place_group = session.blocks.catalog.categories[c]
                .groups
                .iter()
                .position(|g| g.name == group)
                .unwrap_or(0);
        }
    }

    /// The block editor's lasso (captures).
    pub fn set_block_lasso(&mut self, lasso: bool) {
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            session.blocks.lasso = lasso;
        }
    }

    /// Shows the atmosphere workbenches' stages in `layout` (one, compare), on map
    /// `stage` when given (captures).
    pub fn set_atmosphere_view(&mut self, layout: &str, stage: Option<&str>) {
        use crate::atmosphere::workbench::Layout;
        let layout = match layout {
            "compare" => Layout::Compare,
            _ => Layout::One,
        };
        let active = self.active_document();
        if let Some(document) = active.filter(|d| crate::tabs::is_atmosphere(d)) {
            self.atmospheres
                .entry(document.clone())
                .or_insert_with(|| crate::atmosphere::workbench::Session::new(&document));
        }
        for session in self.atmospheres.values_mut() {
            session.layout = layout;
            if let Some(stage) = stage {
                session.stage = Some(stage.to_string());
            }
        }
    }

    /// The block editor's view (captures), by the mode that shows it: "blocks" Terrain,
    /// "generated" Detail, "split" Terrain with Keep detail; "pathing" and "tech" over the
    /// mode's own.
    pub fn set_block_view(&mut self, view: &str) {
        use crate::world::{View, toolbar};
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
            && let Some(view) = View::named(view)
        {
            let state = &mut session.blocks;
            match view {
                View::Blocks | View::Split => {
                    state.keep_detail = view == View::Split;
                    if state.mode == toolbar::Mode::Detail {
                        toolbar::enter_mode(state, toolbar::Mode::Terrain);
                    }
                    state.view = state.mode_view();
                }
                View::Generated => {
                    toolbar::enter_mode(state, toolbar::Mode::Detail);
                    state.view = state.mode_view();
                }
                View::Pathing | View::Tech => state.view = view,
            }
            session.stale = true;
        }
    }

    /// Selects saved camera `id` (looking through it or not), the view over `focus`.
    pub fn show_camera(&mut self, id: &str, look_through: bool, focus: [f32; 2], distance: f32) {
        if let Some(root) = self.active_map_root()
            && let Some(session) = self.maps.get_mut(&root)
        {
            if let Some((_, before)) = session.blocks.looking.take() {
                session.camera = before;
            }
            session.camera.focus = focus;
            session.camera.distance = distance;
            session.blocks.tool = crate::world::BlockTool::Select;
            session.blocks.category = crate::world::toolbar::Category::Select;
            session.blocks.selection = vec![(crate::map::tools::Picked::Camera, id.to_string())];
            if look_through {
                session.blocks.looking = Some((id.to_string(), session.camera));
            }
            session.stale = true;
        }
    }

    pub fn undo_all(&mut self) {
        while let Some(store) = &mut self.store
            && store.undo().is_some()
        {}
    }

    pub fn checked_content(&self) -> Option<Arc<canopy_content::Content>> {
        self.checker.as_ref().and_then(|c| c.content().cloned())
    }

    pub fn show_problems(&mut self, open: bool) {
        self.problems_open = open;
    }

    /// Switches to `kind`'s editor.
    pub fn select(&mut self, kind: Kind) {
        self.current = kind;
    }

    pub(crate) fn chat_ref(&self) -> &crate::assistant::Assistant {
        &self.chat
    }

    pub(crate) fn chat_mut(&mut self) -> &mut crate::assistant::Assistant {
        &mut self.chat
    }

    pub(crate) fn assistant_send(&mut self, text: &str) {
        self.assistant = true;
        let context = self.assistant_context();
        let calls = self.calls.0.clone();
        self.chat.composer = text.to_string();
        self.chat.send(&crate::assistant::Env {
            calls: &calls,
            context,
        });
    }

    pub(crate) fn assistant_provider(&mut self, id: &str) {
        if let Some(provider) = crate::assistant::api::Provider::parse(id) {
            self.chat.settings.provider = provider;
        }
    }

    pub(crate) fn assistant_thread(&mut self, title: &str, messages: Vec<Value>, settings: bool) {
        self.assistant = true;
        self.chat.thread = crate::assistant::Thread {
            id: "capture".into(),
            title: title.into(),
            messages,
            usage: [5_200, 840, 38_000, 0],
            cost: 0.04,
            ..Default::default()
        };
        self.chat.settings_open = settings;
        self.chat.list_open = false;
        self.chat.follow = true;
    }

    pub fn set_assistant(&mut self, open: bool) {
        self.assistant = open;
    }

    /// Opens the current editor's first `n` elements in library order (captures).
    pub fn open_first(&mut self, n: usize) {
        let data = self.data.clone();
        let Ok(package) = &self.package else {
            return;
        };
        let kind = self.current;
        let workspace = self
            .workspaces
            .entry(kind)
            .or_insert_with(|| Workspace::read(package, kind, data.as_deref()));
        let mut elements = Vec::new();
        workspace
            .library
            .nodes
            .iter()
            .for_each(|n| n.elements(&mut elements));
        let first: Vec<Element> = elements.into_iter().take(n).cloned().collect();
        for element in &first {
            workspace.open(element);
        }
    }

    fn rail(&mut self, ui: &mut Ui) {
        egui::Panel::left("rail")
            .exact_size(RAIL)
            .resizable(false)
            .show_separator_line(true)
            .frame(Frame::new().fill(BG).inner_margin(Margin::symmetric(6, 10)))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                    ui.painter().rect_filled(rect, 9, TEXT);
                    icons::paint(
                        ui.painter(),
                        icons::square(rect.center(), 20.0),
                        Icon::Logo,
                        RAISED,
                    );
                    ui.add_space(10.0);
                    for kind in KINDS {
                        let icon = match kind {
                            Kind::Maps => Icon::Map,
                            Kind::Campaigns => Icon::Campaign,
                            Kind::Lab => Icon::Lab,
                            Kind::Units => Icon::Units,
                            Kind::Abilities => Icon::Abilities,
                            Kind::Effects => Icon::Effects,
                            Kind::Buildings => Icon::Buildings,
                            Kind::Races => Icon::Races,
                            Kind::Assets => Icon::Assets,
                            Kind::Atmospheres => Icon::Atmosphere,
                        };
                        if rail_item(ui, icon, kind.label(), self.current == kind)
                            .on_hover_text(kind.name())
                            .clicked()
                        {
                            self.current = kind;
                        }
                    }
                    ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                        if rail_item(ui, Icon::Exit, "Exit", false)
                            .on_hover_text("Back to the main menu")
                            .clicked()
                        {
                            self.leave(Leave::Menu);
                        }
                    });
                });
            });
    }

    fn header(&mut self, ui: &mut Ui) {
        let title = self
            .workspaces
            .get_mut(&self.current)
            .and_then(|w| w.dock.main_surface_mut().find_active_focused())
            .map(|(_, doc)| (doc.name.clone(), doc.document.clone()))
            .map(|(name, document)| {
                let current = self
                    .store
                    .as_mut()
                    .and_then(|s| s.get(&document).ok().flatten())
                    .and_then(|v| v.get("name"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                (current.unwrap_or(name), document)
            });
        let (unsaved, undo, redo) = match &self.store {
            Some(s) => (
                s.dirty().len(),
                s.undo_label().map(str::to_string),
                s.redo_label().map(str::to_string),
            ),
            None => (0, None, None),
        };
        if self
            .notice
            .as_ref()
            .is_some_and(|n| n.2.elapsed() > Duration::from_secs(4))
        {
            self.notice = None;
        }
        if let Some(n) = &self.notice {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(4010).saturating_sub(n.2.elapsed()));
        }
        let notice = self.notice.clone();
        let mut clicked = (false, false, false, false, false);
        let mut travel = None;
        let (can_back, can_forward) = (!self.back.is_empty(), !self.forward.is_empty());
        // The data of a check that passed for the latest edits.
        let testable = self.testable();
        // The open map has an autoplay plan (docs/campaign.md "Autoplay"): Test with AI.
        let planned = (self.current == Kind::Maps)
            .then(|| self.active_document())
            .flatten()
            .and_then(|d| self.workspaces.get(&Kind::Maps).map(|w| w.element(&d)))
            .zip(self.package.as_ref().ok())
            .is_some_and(|(element, package)| {
                package
                    .root
                    .join(&element.path)
                    .join(canopy_content::map::package::AUTOPLAY_SCRIPT)
                    .is_file()
            });
        // The Maps editor's header holds the open map: its root and name (D142).
        let maps = self.current == Kind::Maps;
        let map_root = if maps {
            self.active_document()
                .and_then(|d| crate::map::root_of(&d).map(str::to_string))
        } else {
            None
        };
        let map_name = map_root.as_ref().and_then(|root| {
            self.store
                .as_mut()?
                .get(&format!("{root}/package.json"))
                .ok()
                .flatten()?
                .get("name")?
                .as_str()
                .map(str::to_string)
        });
        let mut load = false;
        let mut rename = None;
        egui::Panel::top("header")
            .exact_size(HEADER)
            .resizable(false)
            .show_separator_line(true)
            .frame(
                Frame::new()
                    .fill(RAISED)
                    .inner_margin(Margin::symmetric(14, 0)),
            )
            .show(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add_space(13.0);
                        ui.label(
                            RichText::new(self.current.name())
                                .size(13.0)
                                .color(TEXT)
                                .strong(),
                        );
                        ui.label(eyebrow("Under the Canopy editor").size(8.0));
                    });
                    ui.add_space(14.0);
                    if maps {
                        // The Maps editor (D142): Load, the map's name to rename in place,
                        // what is unsaved, Save.
                        load = load_button(ui).clicked();
                        match &map_root {
                            Some(root) => {
                                rename = self.map_name_field(
                                    ui,
                                    root,
                                    map_name.as_deref().unwrap_or_default(),
                                );
                            }
                            None => {
                                ui.label(RichText::new("No map open").color(FAINT));
                            }
                        }
                    } else {
                        let package = match &self.package {
                            Ok(p) => p.manifest.id.to_string(),
                            Err(_) => "no package".into(),
                        };
                        chip(ui, &package, "Repository").on_hover_text(
                            "The repository's base package: saving writes its files.",
                        );
                        if let Some((name, document)) = &title {
                            ui.add_space(4.0);
                            ui.label(RichText::new(name).color(TEXT))
                                .on_hover_text(document);
                        }
                    }
                    if unsaved > 0 {
                        let text = match unsaved {
                            1 => "1 unsaved".to_string(),
                            n => format!("{n} unsaved"),
                        };
                        badge(ui, &text, Some(DIRTY));
                    }
                    if maps {
                        clicked.0 = ui
                            .add_enabled(unsaved > 0, primary("Save"))
                            .on_hover_text("Save every changed document (Cmd+S)")
                            .clicked();
                    }
                    if let Some((text, error, _)) = &notice {
                        // A long notice is cut short (whole on hover), so the header's
                        // right-hand controls never leave the window.
                        let color = if *error { ERROR } else { MUTED };
                        let width = NOTICE_WIDTH.min(ui.available_width() * 0.4).max(0.0);
                        ui.allocate_ui(egui::vec2(width, ui.available_height()), |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(text).color(color).size(11.0))
                                    .truncate(),
                            )
                            .on_hover_text(text);
                        });
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if icon_button(ui, Icon::Robot, self.assistant, true)
                            .on_hover_text("Assistant")
                            .clicked()
                        {
                            self.assistant = !self.assistant;
                        }
                        if !maps {
                            if icon_button(ui, Icon::PanelLeft, self.library, true)
                                .on_hover_text("The library")
                                .clicked()
                            {
                                self.library = !self.library;
                            }
                            clicked.0 = ui
                                .add_enabled(unsaved > 0, primary("Save"))
                                .on_hover_text("Save every changed document (Cmd+S)")
                                .clicked();
                        }
                        let (text, dot) = match self.server.as_ref().map(|s| s.port) {
                            Some(port) => (format!("MCP :{port}"), LIVE),
                            None => ("MCP off".to_string(), FAINT),
                        };
                        if status(ui, &text, dot)
                            .on_hover_text("The MCP server for agents")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.mcp_open = true;
                        }
                        let ready = testable.is_some();
                        let hint = if ready {
                            "Play a skirmish against the computer with these edits (unsaved ones included); leave the match to come back"
                        } else {
                            "Fix the problems first: the game loads only a package that passes the check"
                        };
                        clicked.3 = ui
                            .add_enabled(ready, egui::Button::new("Test in game"))
                            .on_hover_text(hint)
                            .on_disabled_hover_text(hint)
                            .clicked();
                        if planned {
                            let hint = if ready {
                                "Play this mission with its autoplay plan steering player 1, sped up; scenes play at normal speed"
                            } else {
                                "Fix the problems first: the game loads only a package that passes the check"
                            };
                            clicked.4 = ui
                                .add_enabled(ready, egui::Button::new("Test with AI"))
                                .on_hover_text(hint)
                                .on_disabled_hover_text(hint)
                                .clicked();
                        }
                        let (line, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
                        ui.painter().rect_filled(line, 0, BORDER);
                        let hint = |verb: &str, label: &Option<String>, keys: &str| match label {
                            Some(l) => format!("{verb} {l} ({keys})"),
                            None => format!("Nothing to {}", verb.to_lowercase()),
                        };
                        clicked.2 = icon_button(ui, Icon::Redo, false, redo.is_some())
                            .on_hover_text(hint("Redo", &redo, "Cmd+Shift+Z"))
                            .clicked();
                        clicked.1 = icon_button(ui, Icon::Undo, false, undo.is_some())
                            .on_hover_text(hint("Undo", &undo, "Cmd+Z"))
                            .clicked();
                        let (line, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
                        ui.painter().rect_filled(line, 0, BORDER);
                        if icon_button(ui, Icon::ChevronRight, false, can_forward)
                            .on_hover_text("Forward")
                            .clicked()
                        {
                            travel = Some(true);
                        }
                        if icon_button(ui, Icon::ChevronLeft, false, can_back)
                            .on_hover_text("Back to where the last link was followed")
                            .clicked()
                        {
                            travel = Some(false);
                        }
                    });
                });
            });
        if load {
            self.map_load = true;
        }
        if let (Some(name), Some(root)) = (rename, &map_root) {
            self.run(Edit {
                label: "Rename map".into(),
                context: Context {
                    editor: Kind::Maps,
                    document: format!("{root}/map.json"),
                    pointer: None,
                },
                commands: vec![Command::Set {
                    document: format!("{root}/package.json"),
                    pointer: "/name".into(),
                    value: Value::String(name),
                    at: None,
                }],
                merge: None,
            });
        }
        if clicked.0 {
            self.request_save();
        }
        if clicked.1 {
            self.undo();
        }
        if clicked.2 {
            self.redo();
        }
        if let Some(ahead) = travel {
            self.travel(ahead);
        }
        if (clicked.3 || clicked.4) && testable.is_some() {
            self.ask_test(clicked.4);
        }
    }

    /// The open map's name in the header, renamed in place (D142): a click types into it,
    /// Enter (or a click elsewhere) takes the new name, Esc gives it up. Returns the new
    /// name when one was taken.
    fn map_name_field(&mut self, ui: &mut Ui, root: &str, current: &str) -> Option<String> {
        let mut text = match &self.map_name {
            Some((r, t)) if r == root => t.clone(),
            _ => current.to_string(),
        };
        let font = egui::FontId::proportional(13.5);
        let width = ui
            .painter()
            .layout_no_wrap(text.clone(), font.clone(), TEXT)
            .size()
            .x;
        let behind = ui.painter().add(egui::Shape::Noop);
        let response = ui.add(
            TextEdit::singleline(&mut text)
                .font(font)
                .text_color(TEXT)
                .frame(Frame::NONE)
                .hint_text("Map name")
                .margin(Margin::symmetric(8, 5))
                .desired_width((width + 6.0).clamp(80.0, 320.0)),
        );
        let (fill, stroke) = if response.has_focus() {
            (BG, Stroke::new(1.0, ACCENT))
        } else if response.hovered() {
            (SELECTED, Stroke::new(1.0, BORDER))
        } else {
            (egui::Color32::TRANSPARENT, Stroke::NONE)
        };
        ui.painter().set(
            behind,
            egui::Shape::rect_filled(response.rect, RADIUS, fill),
        );
        if stroke != Stroke::NONE {
            ui.painter()
                .rect_stroke(response.rect, RADIUS, stroke, egui::StrokeKind::Inside);
        }
        let response = response.on_hover_text("The map's name: click to rename it");
        if response.has_focus() {
            self.map_name = Some((root.to_string(), text.clone()));
        }
        if response.lost_focus() {
            self.map_name = None;
            let cancelled = ui.input(|i| i.key_pressed(Key::Escape));
            let name = text.trim();
            if !cancelled && !name.is_empty() && name != current {
                return Some(name.to_string());
            }
        }
        None
    }

    fn leave_dialog(&mut self, ctx: &egui::Context) {
        let Some(to) = self.leaving else {
            return;
        };
        let unsaved = self.store.as_ref().map_or(0, |s| s.dirty().len());
        let problems = self.problem_count().unwrap_or(0);
        let mut answer = None;
        let response = egui::Modal::new(Id::new("leave"))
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
                ui.label(RichText::new("Unsaved changes").size(14.0).color(TEXT));
                ui.add_space(4.0);
                let what = match unsaved {
                    1 => "One document has".to_string(),
                    n => format!("{n} documents have"),
                };
                ui.label(
                    RichText::new(format!(
                        "{what} changes that are not saved. Save them before leaving?"
                    ))
                    .color(MUTED),
                );
                // Saving writes them as they are: the game loads only a package that passes.
                if problems > 0 {
                    let what = if problems == 1 { "1 problem".to_string() } else { format!("{problems} problems") };
                    ui.label(
                        RichText::new(format!(
                            "The package has {what}: saved as it is, the game will not load it until they are fixed."
                        ))
                        .color(ERROR)
                        .size(11.0),
                    );
                }
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(primary("Save and leave")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Leave without saving").clicked() {
                        answer = Some(false);
                    }
                    if ui.button("Cancel").clicked() {
                        self.leaving = None;
                    }
                });
            });
        if response.should_close() && answer.is_none() {
            self.leaving = None;
        }
        match answer {
            Some(true) => {
                self.save();
                if self.store.as_ref().is_some_and(|s| s.dirty().is_empty()) {
                    self.leaving = None;
                    self.close = Some(to);
                }
            }
            Some(false) => {
                self.leaving = None;
                self.close = Some(to);
            }
            None => {}
        }
    }

    fn assistant(&mut self, ui: &mut Ui) {
        let context = self.assistant_context();
        let calls = self.calls.0.clone();
        let mut close = false;
        egui::Panel::right("assistant")
            .default_size(ASSISTANT)
            .size_range(320.0..=760.0)
            .resizable(true)
            .show_separator_line(true)
            .frame(Frame::new().fill(SUNK))
            .show(ui, |ui| {
                let env = crate::assistant::Env {
                    calls: &calls,
                    context,
                };
                if let Some(crate::assistant::view::Action::Close) = self.chat.show(ui, &env) {
                    close = true;
                }
            });
        if close {
            self.assistant = false;
        }
    }

    /// What the user is looking at, for the assistant's next message: the editor and its
    /// document, and in a campaign (or a mission's map) where in the story it is.
    pub fn assistant_context(&mut self) -> String {
        let open = self.active_document();
        let unsaved = self.store.as_ref().map_or(0, |s| s.dirty().len());
        let problems = self.problem_count();
        let mut lines = vec![format!("Editor: {}", self.current.name())];
        lines.push(match &open {
            Some(document) => format!("Open document: {document}"),
            None => "Open document: none".into(),
        });
        if let Some(document) = &open {
            lines.extend(self.campaign_context(document));
        }
        let tabs: Vec<String> = self
            .workspaces
            .get(&self.current)
            .map(|w| {
                w.dock
                    .iter_all_tabs()
                    .map(|(_, d)| d.document.clone())
                    .collect()
            })
            .unwrap_or_default();
        if tabs.len() > 1 {
            lines.push(format!(
                "Other open tabs: {}",
                tabs.iter()
                    .filter(|t| Some(*t) != open.as_ref())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        lines.push(format!("Unsaved documents: {unsaved}"));
        lines.push(match problems {
            Some(n) => format!("Problems found by the check: {n}"),
            None => "The check is running".into(),
        });
        lines.join("\n")
    }
}

/// Adds to `kinds` the libraries that list `documents`; `true` when every library must
/// be read (the text library names elements of every editor, and a file no editor
/// lists may be anything). A campaign also orders the Maps library's missions.
fn libraries_of<'a>(documents: impl Iterator<Item = &'a str>, kinds: &mut Vec<Kind>) -> bool {
    for document in documents {
        let text = document.starts_with("text/") || document.contains("/text/");
        let Some(kind) = Kind::of_document(document).filter(|_| !text) else {
            return true;
        };
        let campaign = document.starts_with("campaigns/");
        for kind in std::iter::once(kind).chain(campaign.then_some(Kind::Maps)) {
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
    }
    false
}

fn library_panel(
    ui: &mut Ui,
    kind: Kind,
    workspace: &mut Workspace,
    store: &Store,
    package: &Package,
    unused: Option<&std::collections::BTreeSet<String>>,
    cooking: bool,
) -> LibraryAction {
    let mut action = LibraryAction::default();
    egui::Panel::left(Id::new(("library", kind)))
        .default_size(LIBRARY)
        .size_range(180.0..=380.0)
        .resizable(true)
        .show_separator_line(true)
        .frame(
            Frame::new()
                .fill(PANEL)
                .inner_margin(Margin::symmetric(10, 14)),
        )
        .show(ui, |ui| {
            action = library_body(ui, kind, workspace, store, package, unused, cooking);
        });
    action
}

/// The Maps editor's Load button (D142): an open folder, opening the maps' library.
fn load_button(ui: &mut Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Load"));
    let painter = ui.painter();
    let hovered = response.hovered();
    painter.rect(
        rect,
        RADIUS,
        if hovered { SELECTED } else { RAISED },
        Stroke::new(1.0, if hovered { CONTROL } else { BORDER }),
        egui::StrokeKind::Inside,
    );
    icons::paint(
        painter,
        icons::square(rect.center(), 16.0),
        Icon::Load,
        if hovered { TEXT } else { SOFT },
    );
    response
        .on_hover_text("Load a map (Cmd+O)")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The Maps editor's library in its Load dialog (D142): the library as the side panel
/// showed it; picking a map opens it and closes the dialog, as do New map and Import.
/// Returns what was asked for and whether the dialog closes.
fn library_dialog(
    ctx: &egui::Context,
    workspace: &mut Workspace,
    store: &Store,
    package: &Package,
) -> (LibraryAction, bool) {
    let mut action = LibraryAction::default();
    let mut close = false;
    let response = egui::Modal::new(Id::new("map-load"))
        .backdrop_color(egui::Color32::from_black_alpha(150))
        .frame(
            Frame::new()
                .fill(PANEL)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(10)
                .inner_margin(Margin::symmetric(12, 14)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.label(RichText::new("Load a map").size(14.0).color(TEXT).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, false, true)
                        .on_hover_text("Close (Esc)")
                        .clicked()
                    {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            let height = (ctx.content_rect().height() - 160.0).clamp(320.0, 620.0);
            ui.allocate_ui(vec2(440.0, height), |ui| {
                ui.set_min_size(vec2(440.0, height));
                action = library_body(ui, Kind::Maps, workspace, store, package, None, false);
            });
        });
    let opened = std::mem::take(&mut workspace.picked);
    let done = close || opened || response.should_close() || action.create || action.import;
    (action, done)
}

/// A library: its title with New, its search, its buttons and the tree of its elements,
/// its count at the foot. A click on an element opens it.
fn library_body(
    ui: &mut Ui,
    kind: Kind,
    workspace: &mut Workspace,
    store: &Store,
    package: &Package,
    unused: Option<&std::collections::BTreeSet<String>>,
    cooking: bool,
) -> LibraryAction {
    let mut action = LibraryAction::default();
    egui::Panel::bottom(Id::new(("library-footer", kind)))
        .resizable(false)
        .show_separator_line(true)
        .frame(Frame::new().inner_margin(Margin {
            left: 6,
            right: 6,
            top: 8,
            bottom: 0,
        }))
        .show(ui, |ui| {
            let library = &workspace.library;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} {} in {}",
                        library.count,
                        kind.plural(),
                        package.manifest.id
                    ))
                    .color(FAINT)
                    .size(11.0),
                );
                if !library.problems.is_empty() {
                    ui.label(
                        RichText::new(format!("· {} problems", library.problems.len()))
                            .color(DIRTY)
                            .size(11.0),
                    )
                    .on_hover_text(library.problems.join("\n"));
                }
            });
        });
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(eyebrow(&format!("{} library", kind.label())));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let can = kind == Kind::Maps
                || kind == Kind::Campaigns
                || kind == Kind::Lab
                || kind
                    .sections()
                    .iter()
                    .any(|(_, c)| c.form == Storage::Files);
            let hint = if kind == Kind::Maps {
                "New map".to_string()
            } else if kind == Kind::Campaigns {
                "New campaign".to_string()
            } else if kind == Kind::Lab {
                "New scenario".to_string()
            } else if can {
                format!("New in {}", kind.name())
            } else {
                "New elements of this kind come with their editor.".to_string()
            };
            if kind == Kind::Assets {
                // Assets' + is a menu: a new asset, or a ground texture from Poly Haven.
                let plus = icon_button(ui, Icon::Plus, false, true).on_hover_text("New or import");
                egui::Popup::menu(&plus)
                    .id(egui::Id::new("assets-plus"))
                    .show(|ui| {
                        ui.set_min_width(240.0);
                        if ui.add_enabled(can, egui::Button::new(hint.as_str())).clicked() {
                            action.create = true;
                            ui.close();
                        }
                        if ui
                            .button("Import Poly Haven ground texture…")
                            .on_hover_text("A texture's 2K zip from polyhaven.com: Diffuse, Displacement, Normal and Rough")
                            .clicked()
                        {
                            action.import_ground = true;
                            ui.close();
                        }
                    });
            } else {
                action.create = icon_button(ui, Icon::Plus, false, can)
                    .on_hover_text(hint)
                    .clicked();
            }
        });
    });
    ui.add_space(4.0);
    let search = ui.add(
        TextEdit::singleline(&mut workspace.filter)
            .hint_text(format!("Search {}…", kind.plural()))
            .desired_width(f32::INFINITY)
            .margin(Margin {
                left: 26,
                right: 8,
                top: 6,
                bottom: 6,
            }),
    );
    icons::paint(
        ui.painter(),
        icons::square(
            pos2(search.rect.left() + 14.0, search.rect.center().y),
            13.0,
        ),
        Icon::Search,
        FAINT,
    );
    if kind == Kind::Maps {
        action.import = ui
            .button("Import StarCraft II map…")
            .on_hover_text("A StarCraft II melee map as a new block map")
            .clicked();
    }
    if kind == Kind::Assets {
        ui.horizontal(|ui| {
            action.import = ui
                .button("Import…")
                .on_hover_text("A .glb model or a .png image as a new asset")
                .clicked();
            let label = if cooking { "Cooking…" } else { "Cook" };
            action.cook = ui
                .add_enabled(!cooking, egui::Button::new(label))
                .on_hover_text(
                    "Cook the changed assets into the pack; the viewports show them after",
                )
                .clicked();
        });
        ui.checkbox(&mut workspace.unused_only, "Only assets nothing names")
            .on_hover_text("No definition, ability, effect, scenery, biome, map, config file or code names them; delete what you no longer need.");
    }
    ui.add_space(6.0);
    let active = workspace
        .dock
        .main_surface_mut()
        .find_active_focused()
        .map(|(_, d)| d.document.clone());
    let mut open = None;
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let filter = workspace.filter.trim().to_lowercase();
            let shown = Shown {
                active: active.as_deref(),
                store,
            };
            if let Some(unused) = unused {
                let mut all = Vec::new();
                workspace
                    .library
                    .nodes
                    .iter()
                    .for_each(|n| n.elements(&mut all));
                let matches: Vec<_> = all
                    .into_iter()
                    .filter(|e| unused.contains(&e.id))
                    .filter(|e| {
                        filter.is_empty()
                            || e.name.to_lowercase().contains(&filter)
                            || e.id.to_lowercase().contains(&filter)
                    })
                    .collect();
                ui.label(
                    RichText::new(format!("{} unused assets", matches.len()))
                        .color(FAINT)
                        .size(11.0),
                );
                for element in matches {
                    if element_row(ui, 0, element, &shown).clicked() {
                        open = Some(element.clone());
                    }
                }
            } else if filter.is_empty() {
                tree(
                    ui,
                    &workspace.library.nodes,
                    0,
                    &mut workspace.expanded,
                    &shown,
                    &mut open,
                );
            } else {
                let mut all = Vec::new();
                workspace
                    .library
                    .nodes
                    .iter()
                    .for_each(|n| n.elements(&mut all));
                let matches: Vec<_> = all
                    .into_iter()
                    .filter(|e| {
                        e.name.to_lowercase().contains(&filter)
                            || e.id.to_lowercase().contains(&filter)
                    })
                    .collect();
                if matches.is_empty() {
                    ui.label(RichText::new("Nothing matches").color(FAINT));
                }
                for element in matches {
                    if element_row(ui, 0, element, &shown).clicked() {
                        open = Some(element.clone());
                    }
                }
            }
        });
    if let Some(element) = open {
        workspace.open(&element);
        workspace.picked = true;
    }
    action
}

/// What the library's buttons asked for.
#[derive(Default)]
struct LibraryAction {
    create: bool,
    import: bool,
    /// Assets › + › Import Poly Haven ground texture.
    import_ground: bool,
    cook: bool,
}

/// What library rows mark: the open document and unsaved ones.
struct Shown<'a> {
    active: Option<&'a str>,
    store: &'a Store,
}

fn tree(
    ui: &mut Ui,
    nodes: &[Node],
    depth: usize,
    expanded: &mut HashSet<String>,
    shown: &Shown,
    open: &mut Option<Element>,
) {
    for node in nodes {
        match node {
            Node::Folder {
                name,
                path,
                children,
                count,
            } => {
                let is_open = expanded.contains(path);
                let response = row(ui, depth, name, Some(*count), Some(is_open), false, false);
                if response.clicked() {
                    if is_open {
                        expanded.remove(path);
                    } else {
                        expanded.insert(path.clone());
                    }
                }
                if is_open {
                    tree(ui, children, depth + 1, expanded, shown, open);
                }
            }
            Node::Element(element) => {
                if element_row(ui, depth, element, shown).clicked() {
                    *open = Some(element.clone());
                }
            }
        }
    }
}

fn element_row(ui: &mut Ui, depth: usize, element: &Element, shown: &Shown) -> egui::Response {
    row(
        ui,
        depth,
        &element.name,
        None,
        None,
        shown.active == Some(element.document.as_str()),
        tabs::unsaved(shown.store, &element.document),
    )
    .on_hover_text(&element.id)
}

/// Every string in `value`, and what precedes a `/` or `#` in it (pack entries such as
/// `asset.x/image.png`); an asset's own document leaves out its `id`.
fn strings(value: &Value, own: bool, out: &mut std::collections::BTreeSet<String>) {
    match value {
        Value::String(s) => {
            if let Some(head) = s.split(['/', '#']).next() {
                out.insert(head.to_string());
            }
            out.insert(s.clone());
        }
        Value::Array(items) => items.iter().for_each(|v| strings(v, false, out)),
        Value::Object(fields) => {
            for (key, v) in fields {
                if !(own && key == "id") {
                    strings(v, false, out);
                }
            }
        }
        _ => {}
    }
}

/// The text of every `.json`, `.rs` and `.lua` file below `dir`, appended to `out`.
fn collect_text(dir: &std::path::Path, out: &mut String) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_text(&path, out);
        } else if path
            .extension()
            .is_some_and(|e| e == "json" || e == "rs" || e == "lua")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            out.push_str(&text);
            out.push('\n');
        }
    }
}
