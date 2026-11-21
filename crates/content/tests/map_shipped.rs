//! Whatever maps the repository ships must load and pass every rule. No test here names a
//! shipped map: maps change freely in the editor.

use canopy_content::{Content, map};
use std::path::Path;

fn data() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn shipped_maps_are_valid() {
    let content = Content::load(data()).unwrap_or_else(|errors| panic!("{errors}"));
    let maps = map::library(data()).unwrap_or_else(|errors| panic!("{errors}"));
    for file in &maps {
        let loaded = file.load().unwrap_or_else(|errors| panic!("{errors}"));
        // A map with game data of its own (D198) plays with it layered over the base.
        let package = canopy_content::package::Package::open(&file.path)
            .unwrap_or_else(|e| panic!("{}: {e}", file.file));
        let layered;
        let content = if canopy_content::campaign::has_content(&package) {
            let base =
                canopy_content::package::Package::open(&data().join(canopy_content::BASE_DIR))
                    .unwrap_or_else(|e| panic!("{e}"));
            layered =
                Content::from_packages(&[base, package], canopy_content::assets::Files::Check)
                    .unwrap_or_else(|errors| panic!("{}: {errors}", file.file));
            &layered
        } else {
            &content
        };
        let errors = map::validate(&loaded, content);
        assert!(errors.is_empty(), "{}: {errors:#?}", file.file);
        loaded
            .authoring
            .terrain
            .decode()
            .unwrap_or_else(|error| panic!("{}: {error}", file.file));
    }
}
