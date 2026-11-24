//! The repository's `config/` loads and validates, the default biome has a look, and
//! every atmosphere makes a valid look with every biome (D118).

use std::path::Path;

fn data() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn every_config_file_validates() {
    canopy_scene::Players::load(data()).unwrap();
    canopy_scene::Glows::load(data()).unwrap();
    canopy_scene::Look::load(data(), None).unwrap();
    let looks = canopy_content::biome::Looks::base(data()).unwrap_or_else(|e| panic!("{e}"));
    assert!(!looks.biomes.is_empty() && !looks.atmospheres.is_empty());
    for (biome, document) in &looks.biomes {
        for (atmosphere, light) in &looks.atmospheres {
            canopy_render::look::load(biome, document.clone(), atmosphere, light.clone())
                .unwrap_or_else(|e| panic!("{biome} under {atmosphere}: {e}"));
        }
    }
}
