//! Desktop notifications, posted from one worker thread.
//!
//! The caller decides whether a notification is wanted
//! (`Notifications::allows`); this only delivers it. A platform that
//! cannot notify (no D-Bus, macOS outside a bundle) logs once and drops
//! the rest.

use std::sync::mpsc::{self, Sender};

use crate::platform::{Notifier, NotifierSpec, OnClick};

/// One queued notification.
struct Note {
    title: String,
    body: String,
    on_click: Option<OnClick>,
}

/// Handle to the notification worker.
pub(crate) struct Notifications {
    queue: Sender<Note>,
}

impl Notifications {
    /// Starts the worker. The platform notifier is created on first use.
    pub(crate) fn start(spec: NotifierSpec) -> Self {
        let (queue, rx) = mpsc::channel::<Note>();
        super::spawn("notifications", move || {
            let mut notifier: Option<Result<Notifier, ()>> = None;
            for note in rx {
                let ready = notifier.get_or_insert_with(|| {
                    Notifier::new(&spec).map_err(|e| {
                        tracing::warn!(error = %e, "notifications are unavailable");
                    })
                });
                if let Ok(n) = ready
                    && let Err(e) = n.show(&note.title, &note.body, note.on_click)
                {
                    tracing::warn!(error = %e, "notification not shown");
                }
            }
        });
        Self { queue }
    }

    /// Queues a notification.
    pub(crate) fn show(&self, title: String, body: String) {
        self.queue_note(Note {
            title,
            body,
            on_click: None,
        });
    }

    /// Queues a notification that runs `on_click` when clicked (where the
    /// platform reports clicks).
    pub(crate) fn show_clickable(&self, title: String, body: String, on_click: OnClick) {
        self.queue_note(Note {
            title,
            body,
            on_click: Some(on_click),
        });
    }

    fn queue_note(&self, note: Note) {
        if self.queue.send(note).is_err() {
            tracing::warn!("the notification worker is not running");
        }
    }
}
