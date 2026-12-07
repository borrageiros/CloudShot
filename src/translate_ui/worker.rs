//! The translation window's worker thread: installs the models a job needs
//! and translates, keeping the engine loaded while the languages stay the
//! same. Only the newest job counts: older ones still queued are dropped.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use cloudshot::model::translate::Language;

use crate::actions::translate::{self, Progress, TranslateError, Translator};

/// What to translate.
pub(super) struct Job {
    /// Identifies the answer.
    pub(super) id: u64,
    pub(super) from: Language,
    pub(super) to: Language,
    pub(super) text: String,
}

/// What the worker reports.
pub(super) enum Event {
    /// A model of job `id` is downloading.
    Downloading(u64, Progress),
    /// Job `id` is translating.
    Translating(u64),
    /// Job `id` finished.
    Done(u64, String),
    /// Job `id` failed.
    Failed(u64, TranslateError),
}

/// Handle to the worker.
pub(super) struct Worker {
    jobs: Sender<Job>,
    /// The worker's reports.
    pub(super) events: Receiver<Event>,
}

impl Worker {
    /// Starts the worker; `wake` asks the window to repaint.
    pub(super) fn start(
        models: PathBuf,
        wake: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, events) = mpsc::channel();
        std::thread::Builder::new()
            .name("translate".into())
            .spawn(move || {
                let mut loaded: Option<(Language, Language, Translator)> = None;
                while let Ok(mut job) = rx.recv() {
                    // Skip to the newest job: the user typed on.
                    while let Ok(newer) = rx.try_recv() {
                        job = newer;
                    }
                    let event = run(&models, &job, &mut loaded, &tx, &wake);
                    if tx.send(event).is_err() {
                        break;
                    }
                    wake();
                }
            })?;
        Ok(Self { jobs, events })
    }

    /// Queues a job.
    pub(super) fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }
}

fn run(
    models: &std::path::Path,
    job: &Job,
    loaded: &mut Option<(Language, Language, Translator)>,
    tx: &Sender<Event>,
    wake: &impl Fn(),
) -> Event {
    let id = job.id;
    let mut on_progress = |p: Progress| {
        let _ = tx.send(Event::Downloading(id, p));
        wake();
    };
    if let Err(e) = translate::install(models, job.from, job.to, &mut on_progress) {
        tracing::warn!(error = %e, "cannot install the translation models");
        return Event::Failed(id, e);
    }
    let _ = tx.send(Event::Translating(id));
    wake();
    let reuse = loaded
        .as_ref()
        .is_some_and(|(f, t, _)| *f == job.from && *t == job.to);
    if !reuse {
        *loaded = None;
        match Translator::load(models, job.from, job.to) {
            Ok(t) => *loaded = Some((job.from, job.to, t)),
            Err(e) => {
                tracing::warn!(error = %e, "cannot load the translation models");
                return Event::Failed(id, e);
            }
        }
    }
    match loaded {
        Some((_, _, translator)) => {
            let started = std::time::Instant::now();
            let text = translator.translate(&job.text);
            tracing::info!(
                from = job.from.code(),
                to = job.to.code(),
                chars = job.text.chars().count(),
                elapsed_ms = started.elapsed().as_millis(),
                "translated"
            );
            Event::Done(id, text)
        }
        None => Event::Failed(id, TranslateError::Engine("no engine".into())),
    }
}
