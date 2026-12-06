//! The system clipboard, owned by one long-lived worker thread.
//!
//! On X11 and Wayland the clipboard content is served by its owner process,
//! so the `arboard::Clipboard` must outlive the copy: the worker keeps it
//! for the life of the app. Windows also wants every call on one thread.

use std::borrow::Cow;
use std::sync::mpsc::{self, Sender};

use tiny_skia::Pixmap;

/// What to copy.
pub(crate) enum Content {
    /// An image (premultiplied pixmap; converted to straight RGBA).
    Image(Pixmap),
    /// Plain text.
    Text(String),
}

type Done = Box<dyn FnOnce(Result<(), String>) + Send>;

/// Handle to the clipboard worker.
pub(crate) struct Clipboard {
    jobs: Sender<(Content, Done)>,
}

impl Clipboard {
    /// Starts the worker. The OS clipboard is opened on first use.
    pub(crate) fn start() -> Self {
        let (jobs, rx) = mpsc::channel::<(Content, Done)>();
        super::spawn("clipboard", move || {
            let mut clipboard: Option<arboard::Clipboard> = None;
            for (content, done) in rx {
                done(set(&mut clipboard, content));
            }
        });
        Self { jobs }
    }

    /// Copies `content`, then calls `done` on the worker thread.
    pub(crate) fn set(
        &self,
        content: Content,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) {
        if let Err(mpsc::SendError((_, done))) = self.jobs.send((content, Box::new(done))) {
            done(Err("the clipboard worker is not running".into()));
        }
    }
}

fn set(slot: &mut Option<arboard::Clipboard>, content: Content) -> Result<(), String> {
    let clipboard = match slot {
        Some(c) => c,
        None => slot.insert(
            arboard::Clipboard::new().map_err(|e| format!("cannot open the clipboard: {e}"))?,
        ),
    };
    match content {
        Content::Text(text) => clipboard.set_text(text),
        Content::Image(pixmap) => clipboard.set_image(arboard::ImageData {
            width: pixmap.width() as usize,
            height: pixmap.height() as usize,
            bytes: Cow::Owned(cloudshot::render::pixmap_to_rgba(&pixmap)),
        }),
    }
    .map_err(|e| format!("cannot set the clipboard: {e}"))
}
