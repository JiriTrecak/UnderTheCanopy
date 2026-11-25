//! The repository's shipped maps, each with the content it plays on (the base, or the map's
//! own packages layered over it), loaded once per test process (every test of the binary
//! under `cargo test`, each test under nextest). No test names a shipped map.

use canopy_content::{
    Content,
    assets::Files,
    map::{self, MapFile, UtcMap},
};
use std::{
    path::Path,
    sync::{Arc, OnceLock},
};

/// The repository's data folder.
pub fn data() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// A shipped map and the content it plays on.
pub struct Shipped {
    pub file: MapFile,
    pub map: UtcMap,
    pub content: Arc<Content>,
    /// Whether the map layers packages of its own over the base.
    pub layered: bool,
}

/// The base package's content.
pub fn base() -> &'static Arc<Content> {
    static BASE: OnceLock<Arc<Content>> = OnceLock::new();
    BASE.get_or_init(|| Arc::new(Content::load(data()).unwrap_or_else(|errors| panic!("{errors}"))))
}

/// Every shipped map, in the library's order.
pub fn maps() -> &'static [Shipped] {
    static MAPS: OnceLock<Vec<Shipped>> = OnceLock::new();
    MAPS.get_or_init(|| {
        let files = map::library(data()).unwrap_or_else(|errors| panic!("{errors}"));
        assert!(!files.is_empty(), "no shipped map");
        std::thread::scope(|scope| {
            let loading: Vec<_> = files
                .into_iter()
                .map(|file| scope.spawn(move || load(file)))
                .collect();
            loading
                .into_iter()
                .map(|l| l.join().expect("a shipped map loads"))
                .collect()
        })
    })
}

fn load(file: MapFile) -> Shipped {
    let map = file
        .load()
        .unwrap_or_else(|errors| panic!("{}: {errors}", file.file));
    let packages = canopy_content::kinds::match_packages(data(), &file.path)
        .unwrap_or_else(|e| panic!("{}: {e}", file.file));
    let (content, layered) = match Content::layered(&packages, Files::Check) {
        Some(loaded) => (
            Arc::new(loaded.unwrap_or_else(|errors| panic!("{}: {errors}", file.file))),
            true,
        ),
        None => (base().clone(), false),
    };
    Shipped {
        file,
        map,
        content,
        layered,
    }
}

/// Runs `test` on every shipped map, each on its own thread: the maps are independent.
pub fn each(test: impl Fn(&Shipped) + Sync) {
    std::thread::scope(|scope| {
        let test = &test;
        for shipped in maps() {
            scope.spawn(move || test(shipped));
        }
    });
}
