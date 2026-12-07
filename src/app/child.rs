//! Windows that run in their own process: the settings (`--settings`) and
//! the translation window (`--translate`), so a toolkit failure there cannot
//! take the tray app down.
//!
//! Each one is started from a worker thread (no subprocess calls on the main
//! thread), which then waits for the child so it is reaped when it closes.

use std::io::Write;
use std::process::{Child, Command, Stdio};

use crate::actions::{Outcome, OutcomeSink};

/// Opens the settings window.
pub(super) fn open_settings() {
    spawn("open-settings", || match start(&["--settings"], None) {
        Ok(child) => reap(child),
        Err(e) => tracing::warn!(error = %e, "cannot open the settings"),
    });
}

/// Opens the translation window for `text`. The text goes through the
/// child's standard input, never a temporary file. A failure reports
/// [`Outcome::TranslationFailed`].
pub(super) fn open_translation(text: String, sink: OutcomeSink) {
    spawn("open-translation", move || {
        let chars = text.chars().count();
        match start(&["--translate"], Some(&text)) {
            Ok(child) => {
                tracing::info!(chars, "translation window opened");
                reap(child);
            }
            Err(e) => {
                tracing::error!(error = %e, "cannot open the translation window");
                sink(Outcome::TranslationFailed);
            }
        }
    });
}

/// Starts this executable with `args`, writing `input` to its standard
/// input and closing it.
fn start(args: &[&str], input: Option<&str>) -> std::io::Result<Child> {
    let exe = std::env::current_exe()?;
    let mut command = Command::new(exe);
    command.args(args);
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn()?;
    // Dropping `stdin` at the end closes it, so the child sees the end of
    // the text. A failed write leaves the window open with what arrived.
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take())
        && let Err(e) = stdin.write_all(text.as_bytes())
    {
        tracing::warn!(error = %e, "cannot pass the text to the window");
    }
    Ok(child)
}

fn reap(mut child: Child) {
    if let Err(e) = child.wait() {
        tracing::debug!(error = %e, "cannot wait for the child window");
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(work) {
        tracing::warn!(thread = name, error = %e, "cannot start a worker thread");
    }
}
