//! CloudShot binary entry point: parses the command line and dispatches.

mod actions;
mod app;
mod cli;
mod i18n;
mod overlay;
mod pin;
mod platform;
mod present;
mod settings_ui;

use std::path::Path;
use std::process::ExitCode;

use app::instance::{self, Acquired, Request};
use app::store::Paths;
use cli::Command;
use cloudshot::capture::Desktop;

fn main() -> ExitCode {
    let command = match cli::parse(std::env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => return usage_error(&e),
    };
    match command {
        Command::Help => help(),
        Command::CaptureTo(path) => capture_to(&path),
        Command::Settings => {
            let paths = Paths::detect();
            let _log = app::logging::init(&paths.logs);
            open_settings(&paths)
        }
        Command::Run | Command::Capture => {
            let paths = Paths::detect();
            let _log = app::logging::init(&paths.logs);
            let request = if command == Command::Capture {
                Request::Capture
            } else {
                Request::Activate
            };
            match instance::acquire(request) {
                Ok(Acquired::Forwarded) => {
                    tracing::info!(?request, "forwarded to the running instance");
                    ExitCode::SUCCESS
                }
                Ok(Acquired::Primary(listener)) => app::run(app::Launch {
                    listener,
                    capture_now: request == Request::Capture,
                    paths,
                }),
                Err(e) => {
                    tracing::error!(error = %e, "cannot become the single instance");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

/// `--settings`: the settings window. Where it cannot open (no OpenGL,
/// no display), the TOML file opens in a text editor instead; the running
/// app reloads it on save either way.
fn open_settings(paths: &Paths) -> ExitCode {
    if settings_ui::run(paths) == ExitCode::SUCCESS {
        return ExitCode::SUCCESS;
    }
    match platform::open_in_editor(&paths.settings) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(path = %paths.settings.display(), error = %e, "cannot open the settings file");
            ExitCode::FAILURE
        }
    }
}

#[expect(clippy::print_stdout, reason = "CLI output")]
fn help() -> ExitCode {
    println!(
        "{} v{}\n{}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        cli::USAGE
    );
    ExitCode::SUCCESS
}

#[expect(clippy::print_stderr, reason = "CLI output")]
fn usage_error(e: &cli::CliError) -> ExitCode {
    eprintln!("{e}\n{}", cli::USAGE);
    ExitCode::from(2)
}

/// `--capture-to`: diagnostics for the capture backends.
#[expect(clippy::print_stdout, clippy::print_stderr, reason = "CLI output")]
fn capture_to(path: &Path) -> ExitCode {
    let info = platform::info();
    println!(
        "{} v{} - {} ({}, {}-bit)",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        info.os,
        info.arch,
        info.pointer_width,
    );
    let capturer = platform::capturer();
    println!("Capture backend: {}", capturer.name());
    let desktop = match capturer.capture_desktop() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Capture failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    print_desktop(&desktop);
    match save_png(&desktop, path) {
        Ok(()) => {
            println!("Saved {}", path.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Cannot save {}: {e}", path.display());
            ExitCode::FAILURE
        }
    }
}

#[expect(clippy::print_stdout, reason = "CLI output")]
fn print_desktop(desktop: &Desktop) {
    println!(
        "Desktop: {}x{} px, {} monitor(s)",
        desktop.image.width,
        desktop.image.height,
        desktop.monitors.len()
    );
    for m in &desktop.monitors {
        println!(
            "  {:<16} {}x{} at ({}, {}) scale {:.2}{}",
            m.name,
            m.rect.width,
            m.rect.height,
            m.rect.x,
            m.rect.y,
            m.scale,
            if m.primary { " [primary]" } else { "" }
        );
    }
}

fn save_png(desktop: &Desktop, path: &Path) -> Result<(), String> {
    let img = &desktop.image;
    let pixmap = cloudshot::render::pixmap_from_rgba(img.width, img.height, &img.rgba)
        .ok_or("image buffer has the wrong size")?;
    pixmap.save_png(path).map_err(|e| e.to_string())
}
