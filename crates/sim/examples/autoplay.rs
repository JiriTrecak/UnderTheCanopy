//! `canopy autoplay` for developers (`just autoplay`, `just campaign-test`): the library's
//! tool, built with the simulation alone (`canopy_headless::autoplay`).

fn main() -> std::process::ExitCode {
    canopy_headless::autoplay::run(
        std::env::args().skip(1).collect(),
        canopy_content::sources::Sources::new("."),
        canopy_content::assets::Files::Check,
    )
}
