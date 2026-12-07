//! What happens to a capture after the overlay: clipboard, file, OCR,
//! notifications and message boxes.
//!
//! Everything that can block (clipboard, dialogs, file writes, D-Bus /
//! WinRT calls) runs on worker threads; results come back through an
//! [`OutcomeSink`] that the app turns into loop events.

pub(crate) mod clipboard;
pub(crate) mod dialog;
mod https;
pub(crate) mod logs;
pub(crate) mod notify;
pub(crate) mod ocr;
pub(crate) mod quax;
pub(crate) mod save;
pub(crate) mod scp;
pub(crate) mod translate;
pub(crate) mod update;

use std::path::PathBuf;
use std::sync::Arc;

use chrono::{Datelike, Timelike};
use cloudshot::model::output::Timestamp;

/// What was put on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Copied {
    /// The selection image.
    Capture,
    /// Recognised text; the notification preview.
    OcrText {
        /// First characters of the text.
        preview: String,
    },
    /// The link to an uploaded capture.
    UploadLink {
        /// Remote file name.
        file_name: String,
    },
    /// A picked colour: format name (`RGB`…) and the copied text.
    Color {
        /// `RGB`, `HEX` or `HSL`.
        format: &'static str,
        /// The copied value.
        value: String,
    },
}

impl Copied {
    /// What was copied, for the log: never the clipboard content itself.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::OcrText { .. } => "ocr text",
            Self::UploadLink { .. } => "upload link",
            Self::Color { .. } => "colour",
        }
    }
}

/// Result of an action that ran on a worker.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// The clipboard holds the content.
    Copied(Copied),
    /// The clipboard could not be set.
    CopyFailed,
    /// The capture was written to this file.
    Saved(PathBuf),
    /// The user closed the save dialog.
    SaveCancelled,
    /// Writing this file failed.
    SaveFailed(PathBuf),
    /// OCR found this text.
    OcrText {
        /// The recognised text.
        text: String,
        /// Where it goes next.
        purpose: ocr::Purpose,
    },
    /// OCR ran but found no text.
    OcrEmpty,
    /// OCR could not run.
    OcrFailed(ocr::OcrError),
    /// The capture was uploaded; `link` is the clipboard text to set.
    Uploaded {
        /// Remote file name.
        file_name: String,
        /// The clipboard template with the file name, when it has `<image>`.
        link: Option<String>,
    },
    /// The upload failed.
    UploadFailed(UploadError),
    /// The translation window could not be started.
    TranslationFailed,
}

/// Why an upload failed, by provider.
#[derive(Debug)]
pub(crate) enum UploadError {
    /// SCP to the user's server.
    Scp(scp::ScpError),
    /// qu.ax.
    Quax(quax::QuaxError),
}

/// Receives [`Outcome`]s on a worker thread.
pub(crate) type OutcomeSink = Arc<dyn Fn(Outcome) + Send + Sync>;

/// The local time, for file names.
pub(crate) fn now() -> Timestamp {
    let t = chrono::Local::now();
    Timestamp {
        year: t.year(),
        month: t.month(),
        day: t.day(),
        hour: t.hour(),
        minute: t.minute(),
        second: t.second(),
    }
}

/// Starts a named worker thread; logs when the OS refuses.
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(work) {
        tracing::error!(thread = name, error = %e, "cannot start a worker thread");
    }
}
