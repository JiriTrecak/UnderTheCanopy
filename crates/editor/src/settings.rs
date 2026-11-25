//! The editor's settings and remembered state in the user folder, never in the
//! repository: one file, `editor/settings.json`, with a field or section per part (the
//! MCP server, the Maps editor, the assistant). The assistant's keys stay in files of
//! their own (`assistant/`), readable by the user only.

use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "editor/settings.json";

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// The MCP server starts with the editor.
    pub mcp_autostart: bool,
    /// The map document the Maps editor had open last.
    pub last_map: Option<String>,
    /// The editor (rail entry) shown last, by its label.
    pub last_editor: Option<String>,
    pub assistant: Assistant,
}

/// The assistant's choices (`crate::assistant`).
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Assistant {
    pub provider: Option<String>,
    pub anthropic_model: Option<String>,
    pub openai_model: Option<String>,
    pub effort: Option<String>,
}

/// The settings in `user`, or the defaults.
pub fn read(user: &Path) -> Settings {
    std::fs::read_to_string(user.join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Changes the settings in `user` and writes them.
pub fn update(user: &Path, change: impl FnOnce(&mut Settings)) {
    let mut settings = read(user);
    change(&mut settings);
    let file = user.join(FILE);
    let written = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            let value = serde_json::to_value(&settings).unwrap_or_default();
            std::fs::write(&file, crate::document::format(&value))
        });
    if let Err(error) = written {
        tracing::warn!(%error, "editor: cannot keep its settings");
    }
}
