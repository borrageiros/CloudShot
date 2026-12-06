//! Logging to a daily-rotated file in the OS data folder (7 files kept).
//! Debug builds also log to stderr. The level comes from `CLOUDSHOT_LOG`
//! (`EnvFilter` syntax), default `info`.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::MakeWriterExt;

/// Starts logging. Keep the guard alive until exit so buffered lines are
/// flushed. Without a writable folder, logs go to stderr only.
pub(crate) fn init(dir: &Path) -> Option<WorkerGuard> {
    let filter = || EnvFilter::try_from_env("CLOUDSHOT_LOG").unwrap_or_else(|_| "info".into());
    let _ = std::fs::create_dir_all(dir);
    let file = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("cloudshot")
        .filename_suffix("log")
        .max_log_files(7)
        .build(dir);
    match file {
        Ok(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            let writer = writer.and(std::io::stderr.with_max_level(if cfg!(debug_assertions) {
                tracing::Level::TRACE
            } else {
                tracing::Level::ERROR
            }));
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter())
                .with_ansi(false)
                .with_writer(writer)
                .try_init();
            Some(guard)
        }
        Err(e) => {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter())
                .with_writer(std::io::stderr)
                .try_init();
            tracing::warn!(dir = %dir.display(), error = %e, "cannot open the log file");
            None
        }
    }
}
