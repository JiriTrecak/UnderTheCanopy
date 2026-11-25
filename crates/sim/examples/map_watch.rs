//! `canopy watch` for developers (`just map-watch`): the library's tool, built with the
//! simulation alone (`canopy_headless::watch`).

fn main() -> std::process::ExitCode {
    canopy_headless::watch::run(
        std::env::args().skip(1).collect(),
        canopy_content::sources::Sources::new("."),
        canopy_content::assets::Files::Check,
    )
}
