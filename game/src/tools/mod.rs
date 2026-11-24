//! The developer tools (feature `dev-tools`, enabled by the `just` recipes that run them;
//! the shipped game is built without them): offscreen shots of a match (`shot`), the map
//! panel's previews (`previews`) and the render benchmark (`bench-render`, with its
//! allocation counter). The screen
//! captures and the editor's end-to-end harness live beside the screens they drive
//! (`screens::capture`).

pub mod allocs;
pub mod bench;
pub mod cheats;
pub mod previews;
pub mod rig;
pub mod scene_preview;
pub mod shot;
