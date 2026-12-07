//! Logging to a daily file in the log folder, with the level, kept days
//! and folder from the settings, changed while the app runs.
//!
//! Behaviour: docs/BEHAVIOUR.md § Logs. Debug builds also log to stderr.
//! `CLOUDSHOT_LOG` (`EnvFilter` syntax), when set, wins over the level
//! setting. A worker thread owns the file writer: it switches folders,
//! removes expired files (at start, on every change and hourly) and
//! flushes when [`Logging`] is dropped.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use cloudshot::model::log::{FILE_PREFIX, FILE_SUFFIX};
use cloudshot::settings::LogSettings;
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::fmt::writer::{MakeWriterExt, WithMaxLevel};
use tracing_subscriber::layer::{Layered, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Registry, fmt, reload};

use crate::actions::logs;

/// How often expired files are looked for while the app runs.
const PRUNE_INTERVAL: Duration = Duration::from_secs(60 * 60);

type Filter = reload::Layer<EnvFilter, Registry>;
type WithFilter = Layered<Filter, Registry>;
type StderrLayer = fmt::Layer<WithFilter, fmt::format::DefaultFields, fmt::format::Format, Stderr>;
type Stderr = WithMaxLevel<fn() -> std::io::Stderr>;
type WithStderr = Layered<StderrLayer, WithFilter>;
type FileLayer =
    Option<fmt::Layer<WithStderr, fmt::format::DefaultFields, fmt::format::Format, NonBlocking>>;

enum Command {
    Apply(LogSettings),
    Stop,
}

/// The running logger. Keep it alive until exit: dropping it writes the
/// buffered lines.
pub(crate) struct Logging {
    commands: Sender<Command>,
    worker: Option<JoinHandle<()>>,
}

/// The folder logs go to: the configured one, else `default`.
pub(crate) fn folder(default: &Path, settings: &LogSettings) -> PathBuf {
    if settings.folder.is_empty() {
        default.to_path_buf()
    } else {
        PathBuf::from(&settings.folder)
    }
}

/// Whether `CLOUDSHOT_LOG` sets the level instead of the settings. An
/// empty value counts as unset.
pub(crate) fn level_from_env() -> bool {
    std::env::var_os("CLOUDSHOT_LOG").is_some_and(|v| !v.is_empty())
}

/// Starts logging into the folder of `settings` (`default` when none is
/// set). Without a writable folder, logs go to stderr only.
pub(crate) fn init(default: &Path, settings: &LogSettings) -> Logging {
    let from_env = level_from_env()
        .then(|| EnvFilter::try_from_env("CLOUDSHOT_LOG").ok())
        .flatten();
    let env_wins = from_env.is_some();
    let filter = from_env.unwrap_or_else(|| EnvFilter::new(settings.level.directive()));
    let (filter, filter_handle) = reload::Layer::new(filter);
    let stderr_level = if cfg!(debug_assertions) {
        tracing::Level::TRACE
    } else {
        tracing::Level::ERROR
    };
    let stderr: fn() -> std::io::Stderr = std::io::stderr;
    let stderr_layer: StderrLayer = fmt::layer().with_writer(stderr.with_max_level(stderr_level));
    let (file_layer, file_handle) = reload::Layer::new(FileLayer::None);
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(stderr_layer)
        .with(file_layer)
        .try_init();

    let mut state = Worker {
        default: default.to_path_buf(),
        filter: filter_handle,
        file: file_handle,
        env_wins,
        guard: None,
        dir: None,
        settings: settings.clone(),
    };
    state.open(settings);
    let (commands, rx) = mpsc::channel::<Command>();
    let worker = std::thread::Builder::new()
        .name("logging".into())
        .spawn(move || {
            state.prune();
            loop {
                match rx.recv_timeout(PRUNE_INTERVAL) {
                    Ok(Command::Apply(s)) => {
                        state.apply(&s);
                        state.prune();
                    }
                    Err(RecvTimeoutError::Timeout) => state.prune(),
                    Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            // Dropping the guard here writes what is still buffered.
            drop(state);
        });
    if let Err(e) = &worker {
        tracing::warn!(error = %e, "cannot start the logging thread");
    }
    Logging {
        commands,
        worker: worker.ok(),
    }
}

impl Logging {
    /// Applies new log settings; a no-op when they did not change.
    pub(crate) fn apply(&self, settings: &LogSettings) {
        let _ = self.commands.send(Command::Apply(settings.clone()));
    }
}

impl Drop for Logging {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// What the logging thread owns.
struct Worker {
    default: PathBuf,
    filter: reload::Handle<EnvFilter, Registry>,
    file: reload::Handle<FileLayer, WithStderr>,
    env_wins: bool,
    guard: Option<WorkerGuard>,
    /// The folder being written to, once a file is open.
    dir: Option<PathBuf>,
    settings: LogSettings,
}

impl Worker {
    fn apply(&mut self, settings: &LogSettings) {
        if *settings == self.settings {
            return;
        }
        if settings.level != self.settings.level && !self.env_wins {
            match self
                .filter
                .reload(EnvFilter::new(settings.level.directive()))
            {
                Ok(()) => tracing::info!(level = settings.level.name(), "log level changed"),
                Err(e) => tracing::warn!(error = %e, "cannot change the log level"),
            }
        }
        if folder(&self.default, settings) != folder(&self.default, &self.settings) {
            self.open(settings);
        }
        self.settings = settings.clone();
    }

    /// Writes to the folder of `settings` from now on. On failure the
    /// current file stays in use.
    fn open(&mut self, settings: &LogSettings) {
        let dir = folder(&self.default, settings);
        let _ = std::fs::create_dir_all(&dir);
        let appender = Builder::new()
            .rotation(Rotation::DAILY)
            .filename_prefix(FILE_PREFIX)
            .filename_suffix(FILE_SUFFIX)
            .build(&dir);
        match appender {
            Ok(appender) => {
                let (writer, guard) = tracing_appender::non_blocking(appender);
                let layer = fmt::layer().with_ansi(false).with_writer(writer);
                if let Err(e) = self.file.reload(Some(layer)) {
                    tracing::warn!(error = %e, "cannot switch the log file");
                    return;
                }
                // The old guard goes after the switch: its last lines are
                // written to the old folder.
                self.guard = Some(guard);
                if let Some(old) = self.dir.replace(dir.clone()) {
                    tracing::info!(from = %old.display(), to = %dir.display(), "log folder changed");
                }
            }
            Err(e) => {
                tracing::warn!(dir = %dir.display(), error = %e, "cannot open the log file");
            }
        }
    }

    fn prune(&self) {
        let Some(dir) = &self.dir else { return };
        let removed = logs::prune(dir, self.settings.keep_days);
        if removed > 0 {
            tracing::info!(
                removed,
                keep_days = self.settings.keep_days,
                "old logs removed"
            );
        }
    }
}
