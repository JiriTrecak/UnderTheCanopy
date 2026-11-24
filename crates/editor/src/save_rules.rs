//! What saving the package does besides writing its documents, as the shell gives it to
//! the store (`Store::with_rules`): a deleted asset takes the files it lists and then
//! its folder once nothing else is in it, and outline pictures (D110) that no saved
//! outline of their campaign names go.

use crate::document::{FileOf, SaveRules};
use crate::library::DocKind;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

/// The package's rules.
pub const RULES: SaveRules = SaveRules { deleted, saved };

fn deleted(path: &str, file: &Path, saved: &Value) -> std::io::Result<()> {
    if DocKind::of(path) == DocKind::Asset {
        remove_asset_files(file, saved)?;
    }
    Ok(())
}

fn saved(written: &[String], file: &FileOf<'_>) -> std::io::Result<()> {
    let mut swept = BTreeSet::new();
    for path in written {
        if DocKind::of(path) == DocKind::Outline
            && let Some((folder, _)) = path.rsplit_once('/')
            && swept.insert(folder.to_string())
        {
            sweep_pictures(&file(folder))?;
        }
    }
    Ok(())
}

/// Removes the files a deleted asset listed beside its `asset.json` (`manifest`), and the
/// folder when that leaves it empty.
fn remove_asset_files(manifest: &Path, asset: &Value) -> std::io::Result<()> {
    let Some(folder) = manifest.parent() else {
        return Ok(());
    };
    for name in crate::assets::asset_files(asset) {
        match std::fs::remove_file(folder.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    if std::fs::read_dir(folder)?.next().is_none() {
        std::fs::remove_dir(folder)?;
    }
    Ok(())
}

/// Removes the pictures in `outlines/images/` that no outline file beside it names.
fn sweep_pictures(outlines: &Path) -> std::io::Result<()> {
    let images = outlines.join("images");
    if !images.is_dir() {
        return Ok(());
    }
    let mut named = BTreeSet::new();
    for entry in std::fs::read_dir(outlines)?.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "json")
            && let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(outline) = serde_json::from_str::<Value>(&text)
        {
            for picture in outline["images"].as_array().into_iter().flatten() {
                if let Some(file) = picture["file"].as_str() {
                    named.insert(file.to_string());
                }
            }
        }
    }
    for entry in std::fs::read_dir(&images)?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if entry.path().is_file() && !name.starts_with('.') && !named.contains(&name) {
            std::fs::remove_file(entry.path())?;
        }
    }
    if std::fs::read_dir(&images)?.next().is_none() {
        std::fs::remove_dir(&images)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;
    use crate::document::{Command, Context, Store, format};
    use serde_json::json;

    /// A fresh folder for one test, gone with it.
    struct Folder(std::path::PathBuf);

    impl Folder {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn folder(name: &str) -> Folder {
        let path =
            std::env::temp_dir().join(format!("canopy-save-rules-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    fn here(document: &str) -> Context {
        Context {
            editor: Kind::Assets,
            document: document.into(),
            pointer: None,
        }
    }

    #[test]
    fn saving_outlines_removes_the_pictures_none_of_them_names() {
        let folder = folder("outline-pictures");
        let outlines = folder.path().join("campaigns/c.utcc/outlines");
        std::fs::create_dir_all(outlines.join("images")).unwrap();
        let other = json!({"images": [{"file": "b.webp"}]});
        std::fs::write(outlines.join("other.json"), format(&other)).unwrap();
        for name in ["a.webp", "b.webp", "c.webp"] {
            std::fs::write(outlines.join("images").join(name), b"x").unwrap();
        }
        let mut store = Store::new(folder.path()).with_rules(RULES);
        let document = "campaigns/c.utcc/outlines/yard.json";
        store
            .run(
                "Outline",
                here(document),
                vec![Command::Create {
                    document: document.into(),
                    value: json!({"images": [{"file": "a.webp"}]}),
                }],
            )
            .unwrap();
        store.save().unwrap();
        // Each outline's pictures stay, the one nobody names goes.
        let images = outlines.join("images");
        assert!(images.join("a.webp").exists() && images.join("b.webp").exists());
        assert!(!images.join("c.webp").exists());
    }

    #[test]
    fn a_deleted_asset_takes_its_files_and_empty_folder_on_save() {
        let folder = folder("asset-delete");
        let dir = folder.path().join("assets/props/rock");
        std::fs::create_dir_all(&dir).unwrap();
        let asset = json!({"id": "asset.rock", "kind": "prop", "resources": [
            {"role": "geometry", "index": 1, "format": "glb"},
            {"role": "albedo", "index": 2, "format": "png"}
        ]});
        std::fs::write(dir.join("asset.json"), format(&asset)).unwrap();
        std::fs::write(dir.join("geometry.glb"), b"g").unwrap();
        std::fs::write(dir.join("albedo_2.png"), b"a").unwrap();
        let mut store = Store::new(folder.path()).with_rules(RULES);
        let document = "assets/props/rock/asset.json";
        store.get(document).unwrap();
        store
            .run(
                "Delete",
                here(document),
                vec![Command::Delete {
                    document: document.into(),
                }],
            )
            .unwrap();
        assert!(
            dir.join("geometry.glb").exists(),
            "nothing goes before the save"
        );
        store.save().unwrap();
        assert!(!dir.exists());
        // A folder holding something else stays, with that file.
        let other = folder.path().join("assets/props/log");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(
            other.join("asset.json"),
            format(&json!({"id": "asset.log", "resources": []})),
        )
        .unwrap();
        std::fs::write(other.join("notes.txt"), b"keep").unwrap();
        let document = "assets/props/log/asset.json";
        store.get(document).unwrap();
        store
            .run(
                "Delete",
                here(document),
                vec![Command::Delete {
                    document: document.into(),
                }],
            )
            .unwrap();
        store.save().unwrap();
        assert!(other.join("notes.txt").exists() && !other.join("asset.json").exists());
    }
}
