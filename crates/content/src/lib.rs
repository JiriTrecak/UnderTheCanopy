//! Game data: reading, resolving and validating the content the game ships with.
//!
//! Content comes in packages (docs/packages.md, D53).
//! Content is always passed in; nothing here names a shipped id.

pub mod abilities;
pub mod assets;
pub mod atmosphere;
pub mod biome;
pub mod campaign;
pub mod conditions;
pub mod effects;
pub mod error;
pub mod game;
pub mod id;
pub mod items;
pub mod kinds;
pub mod lab;
pub mod look;
pub mod map;
pub mod outline;
pub mod package;
pub mod patch;
pub mod placement;
pub mod reach;
pub mod scatter;
pub mod schema;
pub mod sounds;
pub mod sources;
#[cfg(feature = "testing")]
pub mod testing;
pub mod text;

mod load;
mod registry;

pub use error::{Error, Errors};
pub use id::Id;
pub use kinds::collections;
pub use load::{BASE_DIR, Content};
