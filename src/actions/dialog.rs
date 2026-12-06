//! Message boxes with the Error or Information icon.
//!
//! The dialog is built on the caller's thread, where the parent window
//! lives, and shown from a worker so the event loop keeps running. On
//! Linux rfd uses zenity for message boxes; without it the message only
//! reaches the log.

use rfd::{MessageButtons, MessageDialog, MessageLevel};
use winit::window::Window;

/// Shows an error box, above `parent` when given.
pub(crate) fn error(title: &str, message: &str, parent: Option<&Window>) {
    show(MessageLevel::Error, title, message, parent);
}

/// Shows an information box, above `parent` when given.
pub(crate) fn info(title: &str, message: &str, parent: Option<&Window>) {
    show(MessageLevel::Info, title, message, parent);
}

fn show(level: MessageLevel, title: &str, message: &str, parent: Option<&Window>) {
    tracing::info!(title, ?level, "showing a message box");
    let mut dialog = MessageDialog::new()
        .set_level(level)
        .set_title(title)
        .set_description(message)
        .set_buttons(MessageButtons::Ok);
    if let Some(parent) = parent {
        dialog = dialog.set_parent(parent);
    }
    super::spawn("error-dialog", move || {
        dialog.show();
    });
}
