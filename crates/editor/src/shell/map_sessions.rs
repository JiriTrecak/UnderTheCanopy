//! The shell's side of the open maps: preparing a map's session for its view (its
//! world built and placed, its looks and ground), loading it again when the store
//! changed under it, the Ground textures window's requests (D172), and copies of a map
//! with its unsaved edits for Test in game.

use super::*;

impl Shell {
    /// Loads the map at `root` from the store when it changed (an undo, MCP, a file on disk)
    /// and places its scene again when it changed, at most every 150 ms while a stroke
    /// paints; its world is made again only when what it is made from changed
    /// ([`crate::map::WorldKey`], D145), the generated one on another thread. The split
    /// view's generated world follows [`crate::map::GENERATE_AFTER`] after the last change.
    pub(super) fn prepare_map(&mut self, root: &str) {
        let _span = tracing::info_span!("prepare_map").entered();
        self.load_map(root);
        // The biomes' documents as checked: a change to one places the scene again, and
        // makes its world again only when it changed more than the terrain takes in place.
        let biomes = self.store.as_ref().map_or(0, |s| {
            s.latest_revision(|p| DocKind::of(p) == DocKind::Biome)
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
            .and_then(|content| crate::world::ghost_look(&content, &session.blocks.tools.placing));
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
        let biome = content.biome_of(map).to_string();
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
        session.blocks.tools.patch.biome = Some(Arc::new(resources.looks[&key].biome.clone()));
        // The soils, wall faces and grass kinds the panels paint (D125, D127).
        let layers = crate::previews::Layers::of(&resources.looks[&key].biome);
        session.blocks.pickers.grounds = layers.grounds;
        session.blocks.pickers.walls = layers.walls;
        session.blocks.pickers.grasses = layers.grasses;
        if !session
            .blocks
            .pickers
            .grasses
            .iter()
            .any(|(v, _)| *v == session.blocks.tools.grass)
        {
            session.blocks.tools.grass = 1;
        }
        if session.blocks.caches.palette.biome != biome {
            session.blocks.caches.palette = crate::world::palette::Palette::new(
                &biome,
                &resources.pack,
                &resources.looks[&key],
            );
        }
        session.blocks.caches.palette.set_previews(
            self.package
                .as_ref()
                .ok()
                .map(|p| p.root.join(crate::previews::DIR)),
        );
        // The biomes the map panel's picker offers: the base game's (D194).
        if session.blocks.pickers.biomes.is_empty()
            && let Some(data) = &self.data
        {
            for id in content
                .biomes
                .keys()
                .filter(|id| **id == content.rules.default_biome)
            {
                if !resources.looks.contains_key(id)
                    && let Ok(look) = canopy_scene::Look::of_biome(data, &content, Some(id))
                {
                    resources.looks.insert(id.to_string(), look);
                }
                if let Some(look) = resources.looks.get(id) {
                    session
                        .blocks
                        .pickers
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
        if session.blocks.pickers.atmospheres_source != source {
            session.blocks.pickers.atmospheres = crate::atmosphere::infos(&content);
            session.blocks.pickers.waters = content
                .landscape
                .iter()
                .filter(|a| a.water.is_some())
                .map(|a| (a.id.to_string(), a.name.clone()))
                .collect();
            session.blocks.pickers.weathers = content
                .weathers
                .values()
                .map(|w| (w.id.clone(), w.name.clone()))
                .collect();
            session.blocks.pickers.atmospheres_source = source;
        }
        // The Scatter brush's sets (D164).
        if session.blocks.tools.scatter.sets_source != source {
            session.blocks.tools.scatter.sets = crate::world::scatter::infos(&content);
            session.blocks.tools.scatter.sets_source = source;
        }
        // The Patch tool's recipes (D169).
        if session.blocks.tools.patch.recipes_source != source {
            session.blocks.tools.patch.recipes = crate::world::patch::recipes(&content);
            session.blocks.tools.patch.recipes_source = source;
        }
        // What Place can put down, from the content of the last passing check.
        if session.blocks.pickers.catalog.source != source {
            session.blocks.pickers.catalog = crate::world::catalog::Catalog::new(&content);
            session.blocks.pickers.catalog.source = source;
        }
        // The package's documents outside the map, when this content came: a change there
        // (a biome, scenery, an atmosphere) makes the worlds again, an edit of the map's
        // own placements does not.
        if session.outside.0 != source {
            let prefix = format!("{root}/");
            let revision = self.store.as_ref().map_or(0, |s| {
                // Biomes count by what they make ([`crate::map::WorldKey`]): a ground
                // layer's numbers and tiles change the terrain in place (D171).
                s.latest_revision(|p| !p.starts_with(&prefix) && DocKind::of(p) != DocKind::Biome)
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
                        &mut session.blocks.caches.mesh,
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
    pub(super) fn ground_shot(&mut self, root: &str) -> Option<Arc<crate::ground::Shot>> {
        let biome = self.maps.get(root)?.map.as_ref()?.biome.clone()?;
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
    pub(super) fn ground_requests(&mut self) {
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

    pub(super) fn keep_ground(
        &mut self,
        request: &crate::ground::KeepRequest,
    ) -> Result<String, String> {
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
    pub(crate) fn unsaved_map(&self, root: &str) -> Result<Option<std::path::PathBuf>, String> {
        let Some(store) = &self.store else {
            return Ok(None);
        };
        if store.overlay().below(root).0.is_empty() {
            return Ok(None);
        }
        self.overlaid_copy(root).map(Some)
    }

    /// A copy of the nested package at `root` (a map or a campaign) with its unsaved edits,
    /// in a temporary folder of this process, for the game to play.
    pub(crate) fn overlaid_copy(&self, root: &str) -> Result<std::path::PathBuf, String> {
        let (Some(store), Ok(package)) = (&self.store, &self.package) else {
            return Err("No package".into());
        };
        let name = root.rsplit('/').next().unwrap_or(root);
        let target = std::env::temp_dir()
            .join(format!("canopy-editor-test-{}", std::process::id()))
            .join(name);
        let _ = std::fs::remove_dir_all(&target);
        crate::map::write_overlaid(
            &package.root.join(root),
            &store.overlay().below(root),
            &target,
        )
        .map_err(|e| format!("The edits of {root} could not be copied: {e}"))?;
        Ok(target)
    }

    /// Loads the map at `root` into its session when the store changed since (an undo,
    /// MCP, a file on disk), unless the session made that change itself.
    pub(super) fn load_map(&mut self, root: &str) {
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
}
