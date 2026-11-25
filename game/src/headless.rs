//! `canopy autoplay` and `canopy watch` (docs/campaign.md "Autoplay", "Watching one
//! headless"): the headless tools a map or campaign maker runs on the installed game's
//! data, without the source. The tools are the library's ([`canopy_headless`]); this finds
//! the data they read by default and whether its art is cooked.

use crate::paths::Paths;
use anyhow::Result;
use canopy_content::assets::Files;
use std::{path::PathBuf, process::ExitCode};

/// A headless tool: its arguments, the data folder `--data` defaults to, and whether
/// loading checks asset files; its exit code.
type Tool = fn(Vec<String>, PathBuf, Files) -> ExitCode;

/// The commands that run a headless tool, by name.
pub const TOOLS: [(&str, Tool); 2] = [
    ("autoplay", canopy_headless::autoplay::run),
    ("watch", canopy_headless::watch::run),
];

/// Runs `tool` with the arguments after its command on the game's data (`--data`, else
/// the installed game's).
pub fn run(tool: Tool, arguments: Vec<String>) -> Result<ExitCode> {
    if canopy_headless::support::asks_help(&arguments) {
        return Ok(tool(arguments, PathBuf::new(), Files::Skip));
    }
    let named = arguments
        .iter()
        .position(|a| a == "--data")
        .and_then(|i| arguments.get(i + 1))
        .map(PathBuf::from);
    let data = Paths::resolve(named)?.data;
    let files = if crate::data::is_packaged(&data) {
        Files::Skip
    } else {
        Files::Check
    };
    Ok(tool(arguments, data, files))
}
