//! The light bake's cache (D186): a map's bake kept in the user's cache folder by what it
//! was made from ([`canopy_render::bake::bake_key`]), so a map loads its light instead of
//! baking it again. The newest few are kept.

use canopy_render::{Gpu, Renderer, bake::LightBake};
use std::path::Path;

/// The cache's folder, in the user's cache.
const FOLDER: &str = "light";
/// Bakes kept (the newest).
const KEPT: usize = 12;

/// Lights the world the renderer just installed: its bake from the cache (`cache`, the
/// user's cache folder, `Paths::cache`), or baked now and kept. Nothing when the world needs
/// none (no ground, or an imported bake).
pub fn light_world(renderer: &mut Renderer, gpu: &Gpu, cache: &Path) {
    if !renderer.light_bake_pending() {
        return;
    }
    let Some(key) = renderer.light_bake_key() else {
        return;
    };
    let folder = cache.join(FOLDER);
    let file = folder.join(format!("{key:016x}.bake"));
    if let Some(bake) = std::fs::read(&file)
        .ok()
        .and_then(|bytes| LightBake::from_bytes(&bytes).ok())
    {
        renderer.set_light_bake(gpu, &bake);
        return;
    }
    let Some(bake) = renderer.bake_light(gpu) else {
        return;
    };
    let written =
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&file, bake.to_bytes()));
    if let Err(error) = written {
        tracing::warn!(%error, file = %file.display(), "light bake not kept");
        return;
    }
    prune(&folder);
}

/// Removes all but the newest [`KEPT`] bakes.
fn prune(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut bakes: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "bake"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    bakes.sort_by_key(|b| std::cmp::Reverse(b.0));
    for (_, path) in bakes.into_iter().skip(KEPT) {
        let _ = std::fs::remove_file(path);
    }
}
