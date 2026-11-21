//! The player's persistent stores (D203, docs/scripting.md "Persistent store"): what a
//! map's script keeps for the person playing on this machine across matches, one file a
//! map in the user folder's `persistent`, signed the way StarCraft II signs its banks.
//!
//! The signature binds the values to this installation and the map: a file edited by
//! hand or copied from another machine reads as empty (the file is kept aside, never
//! lost). It guards against casual editing only; anyone with the game can sign a file.
//!
//! A match starts with every player's store (every machine must, D4): a local match
//! reads this player's before its first tick; online, each game sends its own in the
//! lobby and the match server hands them all to every game (protocol 3, D204). Each game
//! writes back its own player's when the match is decided or left; replays and tools
//! keep nothing.

use crate::{paths::Paths, settings::write_atomic};
use anyhow::{Context as _, Result};
use canopy_sim::mission::sandbox::Scalar;
use serde::{Deserialize, Serialize};
use sha2::Digest as _;
use std::collections::BTreeMap;
use std::path::Path;

/// What the signature mixes in besides the installation, the map and the values.
const SIGNING: &[u8] = b"under-the-canopy/persistent-store/1\0leaf-litter";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    map: String,
    entries: BTreeMap<String, Scalar>,
    signature: String,
}

/// The store player keeps for `map`; empty when there is none, or it is not this
/// installation's (moved aside as `<map>.rejected.json`).
pub fn load(paths: &Paths, map: &str) -> BTreeMap<String, Scalar> {
    let Some(path) = paths.persistent_store(map) else {
        return BTreeMap::new();
    };
    match read(&path, &paths.user, map) {
        Ok(Some(entries)) => entries,
        Ok(None) => BTreeMap::new(),
        Err(error) => {
            tracing::warn!(%error, map, "persistent store rejected");
            let aside = path.with_extension("rejected.json");
            if let Err(error) = std::fs::rename(&path, &aside) {
                tracing::warn!(%error, "cannot move the rejected store aside");
            }
            BTreeMap::new()
        }
    }
}

/// Keeps `entries` as player's store for `map`.
pub fn save(paths: &Paths, map: &str, entries: &BTreeMap<String, Scalar>) -> Result<()> {
    let path = paths
        .persistent_store(map)
        .with_context(|| format!("no store for map {map}"))?;
    let file = File {
        map: map.to_string(),
        entries: entries.clone(),
        signature: signature(&paths.user, map, entries)?,
    };
    write_atomic(&path, &serde_json::to_vec_pretty(&file)?)
}

fn read(path: &Path, user: &Path, map: &str) -> Result<Option<BTreeMap<String, Scalar>>> {
    let text = match std::fs::read(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    let file: File = serde_json::from_slice(&text).context("not a persistent store")?;
    anyhow::ensure!(file.map == map, "the store of map {}", file.map);
    anyhow::ensure!(
        file.signature == signature(user, map, &file.entries)?,
        "the signature does not match"
    );
    Ok(Some(file.entries))
}

/// The signature of `entries` for `map` on this installation.
fn signature(user: &Path, map: &str, entries: &BTreeMap<String, Scalar>) -> Result<String> {
    let install = crate::feedback::install_id(user);
    let mut digest = sha2::Sha256::new();
    for part in [SIGNING, install.as_bytes(), map.as_bytes()] {
        digest.update(part);
        digest.update([0]);
    }
    digest.update(serde_json::to_vec(entries)?);
    Ok(digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(name: &str) -> Paths {
        let user = crate::settings::temp_folder(name);
        Paths {
            data: user.clone(),
            cache: user.join("cache"),
            replays: user.join("replays"),
            user,
        }
    }

    #[test]
    fn a_store_comes_back_as_kept_and_an_edited_one_reads_empty_and_stays_aside() {
        let paths = paths("persistent-store");
        let mut entries = BTreeMap::new();
        entries.insert("wins".to_string(), Scalar::Integer(3));
        entries.insert(
            "best".to_string(),
            Scalar::table(vec![("kills".into(), Scalar::Integer(9))]),
        );
        assert!(load(&paths, "lanes").is_empty(), "nothing kept yet");
        save(&paths, "lanes", &entries).unwrap();
        assert_eq!(load(&paths, "lanes"), entries);
        assert!(
            load(&paths, "other").is_empty(),
            "another map's store is its own"
        );

        let path = paths.persistent_store("lanes").unwrap();
        let text = std::fs::read_to_string(&path).unwrap().replace("3", "300");
        std::fs::write(&path, text).unwrap();
        assert!(
            load(&paths, "lanes").is_empty(),
            "an edited store is refused"
        );
        assert!(path.with_extension("rejected.json").is_file());
        assert!(paths.persistent_store("../escape").is_none());
    }
}
