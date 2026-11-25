//! Under the Canopy: the game executable.

// First, so `tr!` reaches every module below (D96).
#[macro_use]
mod text;
mod app;
mod campaign;
mod check;
mod clipboard;
mod data;
mod feedback;
mod files;
mod format;
mod gpu;
mod headless;
mod light_bake;
mod live;
mod options;
mod paths;
mod persistent;
mod play;
mod replay;
mod saves;
mod screens;
mod settings;
mod sim;
mod telemetry;
#[cfg(feature = "dev-tools")]
mod tools;
mod update;
mod view;
mod world;

use anyhow::Result;
use options::Command;
use std::process::ExitCode;
use winit::event_loop::EventLoop;

fn main() -> Result<ExitCode> {
    telemetry::init();
    // The simulation's worker threads (`canopy_sim::parallel`) work inside ticks.
    if let Err(error) = rayon::ThreadPoolBuilder::new()
        .start_handler(|_| {
            canopy_render::priority::raise_current_thread();
        })
        .build_global()
    {
        tracing::debug!(%error, "worker threads left at their priority");
    }
    let command = std::env::args().nth(1);
    if command.as_deref() == Some("check") {
        return check::run(std::env::args().skip(2)).map(|()| ExitCode::SUCCESS);
    }
    if let Some((_, tool)) = headless::TOOLS
        .iter()
        .find(|(name, _)| command.as_deref() == Some(name))
    {
        return headless::run(*tool, std::env::args().skip(2).collect());
    }
    if std::env::args().skip(1).any(|a| a == "--help" || a == "-h") {
        print!("{}", options::USAGE);
        return Ok(ExitCode::SUCCESS);
    }
    if command.as_deref() == Some("bench-render") {
        #[cfg(feature = "dev-tools")]
        let result = tools::bench::run(std::env::args().skip(2));
        #[cfg(not(feature = "dev-tools"))]
        let result = no_dev_tools();
        telemetry::print_span_times();
        return result.map(|()| ExitCode::SUCCESS);
    }
    let options = options::Options::parse(std::env::args().skip(1))?;
    let paths = paths::Paths::resolve(options.data.clone())?;
    tracing::info!(data = %paths.data.display(), user = %paths.user.display(), "starting");
    if matches!(options.command, Command::Edit | Command::Mcp) && paths.repository().is_none() {
        anyhow::bail!(
            "the editor edits a repository checkout's base package; {} is not one (run `just edit` in the repository, or pass --data <checkout>)",
            paths.data.display()
        );
    }
    let result = match &options.command {
        #[cfg(feature = "dev-tools")]
        Command::Shot { out, size } => tools::shot::run(&options, &paths, out, *size),
        #[cfg(feature = "dev-tools")]
        Command::CaptureScreens {
            out,
            size,
            scale,
            only,
        } => screens::capture::run(&paths, out, *size, *scale, only.as_deref()),
        #[cfg(feature = "dev-tools")]
        Command::Previews { kinds, missing } => tools::previews::run(&paths, kinds, *missing),
        #[cfg(not(feature = "dev-tools"))]
        Command::Shot { .. } | Command::CaptureScreens { .. } | Command::Previews { .. } => {
            no_dev_tools()
        }
        Command::Replay {
            file,
            record: Some((map, ticks)),
            ..
        } => replay::verify::record_stand_in(&paths, map, *ticks, file),
        Command::Replay {
            file, verify: true, ..
        } => replay::verify::run(&paths, file),
        Command::Mcp => {
            canopy_editor::serve_headless(app::editor_setup(&paths)).map_err(anyhow::Error::msg)
        }
        Command::Play | Command::Edit | Command::Replay { .. } => {
            // The interface's system fonts scan while the window and the GPU start.
            canopy_ui::text::preload_system_fonts();
            let event_loop = EventLoop::new()?;
            let mut app = app::App::new(options, paths);
            event_loop.run_app(&mut app)?;
            app.finish()
        }
    };
    telemetry::print_span_times();
    result.map(|()| ExitCode::SUCCESS)
}

/// What the shipped game answers a developer tool's command.
#[cfg(not(feature = "dev-tools"))]
fn no_dev_tools() -> Result<()> {
    anyhow::bail!(
        "this build has no developer tools: build with `--features dev-tools` (the `just` recipes do)"
    )
}
