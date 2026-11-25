//! The headless tools a map or campaign maker runs without the source (docs/campaign.md
//! "Autoplay", "Watching one headless"): [`autoplay`] plays missions with their autoplay
//! plans, [`watch`] watches a map play itself with a computer in every seat. The game
//! binary ships them as `canopy autoplay` and `canopy watch`; the simulation's examples of
//! the same names run them for developers (`just autoplay`, `just map-watch`). Each tool
//! takes its arguments and the data folder `--data` defaults to, prints what it finds and
//! returns its exit code. The other headless tools share [`support`].

pub mod autoplay;
pub mod support;
pub mod watch;
