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
mod translate_ui;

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
        Command::TranslateText { from, to } => translate_text(&from, &to),
        Command::Translate => {
            let paths = Paths::detect();
            let _log = start_logging(&paths);
            translate_ui::run(&paths, read_stdin())
        }
        Command::Settings => {
            let paths = Paths::detect();
            let _log = start_logging(&paths);
            open_settings(&paths)
        }
        Command::Run | Command::Capture => {
            let paths = Paths::detect();
            let log = start_logging(&paths);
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
                    log,
                }),
                Err(e) => {
                    tracing::error!(error = %e, "cannot become the single instance");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

/// Logging with the level and folder of the settings file.
fn start_logging(paths: &Paths) -> app::logging::Logging {
    let settings = app::store::log_settings(&paths.settings);
    app::logging::init(&paths.logs, &settings)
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

/// Standard input as text; empty when it is a terminal (the window was
/// opened by hand) or cannot be read.
fn read_stdin() -> String {
    use std::io::{IsTerminal, Read};
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return String::new();
    }
    let mut text = String::new();
    if let Err(e) = stdin.read_to_string(&mut text) {
        tracing::warn!(error = %e, "cannot read the text to translate");
    }
    text
}

/// `--translate-text`: diagnostics for translation (models, engine).
#[expect(clippy::print_stdout, clippy::print_stderr, reason = "CLI output")]
fn translate_text(from: &str, to: &str) -> ExitCode {
    use cloudshot::model::translate::{self, Language};
    use std::io::Read;

    let Some(to) = Language::from_code(to) else {
        eprintln!("Unknown target language: {to}");
        return ExitCode::from(2);
    };
    let mut text = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut text) {
        eprintln!("Cannot read standard input: {e}");
        return ExitCode::FAILURE;
    }
    let paths = Paths::detect();
    let from = if from == "auto" {
        let ocr = app::store::read(&paths.settings)
            .map(|s| s.ocr_languages)
            .unwrap_or_default();
        let guess = translate::source_language(&text, &ocr, to);
        eprintln!(
            "Source language: {guess} ({})",
            if translate::detect(&text).is_some() {
                "detected"
            } else {
                "from the OCR languages"
            }
        );
        guess
    } else if let Some(lang) = Language::from_code(from) {
        lang
    } else {
        eprintln!("Unknown source language: {from}");
        return ExitCode::from(2);
    };
    let route: Vec<String> = translate::route(from, to)
        .iter()
        .map(|p| p.name())
        .collect();
    eprintln!("Route: {}", route.join(", "));
    let dir = &paths.translation;
    let started = std::time::Instant::now();
    let mut last = 0;
    let installed = actions::translate::install(dir, from, to, &mut |p| {
        let percent = p.done * 100 / p.total.max(1);
        if percent >= last + 10 || p.done == p.total {
            last = percent;
            eprintln!(
                "Downloading {}: {percent}% of {} bytes",
                p.pair.name(),
                p.total
            );
        }
    });
    if let Err(e) = installed {
        eprintln!("Cannot install the models: {e}");
        return ExitCode::FAILURE;
    }
    let loaded = std::time::Instant::now();
    let translator = match actions::translate::Translator::load(dir, from, to) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("Cannot load the models: {e}");
            return ExitCode::FAILURE;
        }
    };
    let translating = std::time::Instant::now();
    let result = translator.translate(&text);
    eprintln!(
        "Models ready in {:?}, loaded in {:?}, translated in {:?}",
        loaded - started,
        translating - loaded,
        translating.elapsed()
    );
    println!("{result}");
    ExitCode::SUCCESS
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
