//! What the app does with overlay commands and worker results: copy, save,
//! pin, OCR, translation, colour pick, notifications and message boxes.
//!
//! Behaviour: docs/BEHAVIOUR.md § Actions.

use cloudshot::model::overlay::Command as OverlayCommand;
use cloudshot::settings::NotificationKind;
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorIcon, Window};

use super::{App, child, outcome_sink, window_icon};
use crate::actions::clipboard::Content;
use crate::actions::ocr::{self, OcrError, Purpose};
use crate::actions::save::{self, DialogTexts};
use crate::actions::{Copied, Outcome, dialog};
use crate::pin::{PinTexts, PinWindow};

impl App {
    /// Acts on what the overlay asks for.
    pub(super) fn overlay_command(
        &mut self,
        event_loop: &ActiveEventLoop,
        command: OverlayCommand,
    ) {
        let Some(session) = &self.overlay else { return };
        tracing::info!(?command, "overlay command");
        match command {
            OverlayCommand::Close => self.close_overlay(),
            OverlayCommand::Copy => {
                let image = session.export(true);
                self.close_overlay();
                if let Some(image) = image {
                    self.copy(Content::Image(image), Copied::Capture);
                }
            }
            OverlayCommand::PickColor(p) => {
                let picked = session.color_text(p);
                self.close_overlay();
                if let Some((format, value)) = picked {
                    self.copy(
                        Content::Text(value.clone()),
                        Copied::Color { format, value },
                    );
                }
            }
            OverlayCommand::Pin => {
                let image = session.export(true);
                let monitor = session.monitor();
                let Some(image) = image else { return };
                // Notify, close the overlay, then show the pin, so the pin is
                // not created under the topmost overlay.
                self.notify(NotificationKind::Pin, "pin", &[]);
                self.close_overlay();
                let texts = PinTexts {
                    title: self.catalog.t("pin.title"),
                    on_top: self.catalog.t("pin.on_top"),
                };
                let (width, height) = (image.width(), image.height());
                match PinWindow::open(event_loop, image, monitor, &texts, window_icon()) {
                    Ok(pin) => {
                        self.pins.push(pin);
                        tracing::info!(width, height, open = self.pins.len(), "pin opened");
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "cannot open the pin window");
                        self.error(&self.catalog.t("error.pin"), None);
                    }
                }
            }
            OverlayCommand::Save => self.save(),
            OverlayCommand::Ocr => self.ocr(Purpose::Copy),
            OverlayCommand::Translate => self.ocr(Purpose::Translate),
            OverlayCommand::Scp => self.upload(),
        }
    }

    /// Opens the save dialog. The overlay stays open, ignoring input, until
    /// the dialog closes.
    ///
    /// The overlay closes only once the file is written: a cancelled
    /// dialog keeps the capture.
    fn save(&mut self) {
        if self.overlay_busy {
            return;
        }
        let Some(session) = &mut self.overlay else {
            return;
        };
        let Some(image) = session.export(true) else {
            return;
        };
        session.begin_busy(CursorIcon::Default);
        self.overlay_busy = true;
        let texts = DialogTexts {
            png: self.catalog.t("save.filter_png"),
            jpeg: self.catalog.t("save.filter_jpeg"),
            all: self.catalog.t("save.filter_all"),
        };
        let parent = self.overlay.as_ref().and_then(|s| s.main_window());
        save::run(
            image,
            &texts,
            self.last_save_dir.as_deref(),
            parent,
            outcome_sink(&self.proxy),
        );
    }

    /// Recognises the selection without annotations, for `purpose`. The
    /// overlay waits (busy cursor, input ignored) and closes once text is
    /// found.
    fn ocr(&mut self, purpose: Purpose) {
        if self.overlay_busy {
            return;
        }
        let Some(session) = &mut self.overlay else {
            return;
        };
        let Some(image) = session.export(false) else {
            return;
        };
        session.begin_busy(CursorIcon::Progress);
        self.overlay_busy = true;
        ocr::run(
            image,
            self.settings.ocr_languages.clone(),
            self.settings.ocr_model,
            purpose,
            outcome_sink(&self.proxy),
        );
    }

    pub(super) fn copy(&self, content: Content, what: Copied) {
        let sink = outcome_sink(&self.proxy);
        let kind = what.kind();
        self.clipboard.set(content, move |result| {
            sink(match result {
                Ok(()) => {
                    tracing::info!(what = kind, "copied to the clipboard");
                    Outcome::Copied(what)
                }
                Err(e) => {
                    tracing::warn!(what = kind, error = %e, "copy failed");
                    Outcome::CopyFailed
                }
            });
        });
    }

    /// A worker finished.
    pub(super) fn action_finished(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Copied(Copied::Capture) => self.notify(NotificationKind::Copy, "copy", &[]),
            Outcome::Copied(Copied::Color { format, value }) => self.notify(
                NotificationKind::ColorPicker,
                "color",
                &[("format", format), ("value", &value)],
            ),
            Outcome::Copied(Copied::OcrText { preview }) => {
                self.notify(NotificationKind::Ocr, "ocr", &[("preview", &preview)]);
            }
            Outcome::Copied(Copied::UploadLink { file_name }) => {
                self.upload_link_copied(&file_name);
            }
            Outcome::Uploaded { file_name, link } => self.uploaded(file_name, link),
            Outcome::UploadFailed(e) => self.upload_failed(&e),
            Outcome::CopyFailed => self.error(&self.catalog.t("error.copy"), None),
            Outcome::Saved(path) => {
                self.overlay_busy = false;
                self.last_save_dir = path.parent().map(Into::into);
                self.close_overlay();
                self.notify(NotificationKind::Save, "save", &[]);
            }
            Outcome::SaveCancelled => self.overlay_idle(),
            Outcome::SaveFailed(path) => {
                self.overlay_idle();
                let message = self
                    .catalog
                    .t_args("error.save", &[("path", &path.display().to_string())]);
                let parent = self.overlay.as_ref().and_then(|s| s.main_window());
                self.error(&message, parent);
            }
            Outcome::OcrText {
                text,
                purpose: Purpose::Copy,
            } => {
                self.close_overlay();
                let preview = cloudshot::model::ocr::preview(&text);
                self.copy(Content::Text(text), Copied::OcrText { preview });
            }
            Outcome::OcrText {
                text,
                purpose: Purpose::Translate,
            } => {
                self.close_overlay();
                child::open_translation(text, outcome_sink(&self.proxy));
            }
            Outcome::TranslationFailed => self.error(&self.catalog.t("error.translate"), None),
            Outcome::OcrEmpty => {
                self.overlay_idle();
                let parent = self.overlay.as_ref().and_then(|s| s.main_window());
                dialog::info(
                    &self.catalog.t("ocr.empty_title"),
                    &self.catalog.t("ocr.empty"),
                    parent,
                );
            }
            Outcome::OcrFailed(e) => {
                self.overlay_idle();
                let message = match e {
                    OcrError::NotFound => self.catalog.t("error.ocr_not_found"),
                    OcrError::MissingLanguages(langs) => self
                        .catalog
                        .t_args("error.ocr_languages", &[("languages", &langs.join(", "))]),
                    OcrError::Timeout => self.catalog.t("error.ocr_timeout"),
                    OcrError::Failed(_) => self.catalog.t("error.ocr"),
                };
                let parent = self.overlay.as_ref().and_then(|s| s.main_window());
                self.error(&message, parent);
            }
        }
    }

    /// A dialog or worker of the overlay finished without closing it.
    fn overlay_idle(&mut self) {
        self.overlay_busy = false;
        if let Some(session) = &mut self.overlay {
            session.end_busy();
        }
    }

    /// Closes the overlay; pins get "always on top" back.
    pub(super) fn close_overlay(&mut self) {
        if let Some(session) = self.overlay.take() {
            session.close(&mut self.spare_windows);
            tracing::info!("overlay closed");
        }
        self.overlay_busy = false;
        self.capture_ended();
    }

    /// No capture or overlay is in progress any more.
    pub(super) fn capture_ended(&mut self) {
        self.capturing = false;
        for pin in &mut self.pins {
            pin.set_capture_in_progress(false);
        }
    }

    /// Posts the `notify.{key}` notification when the settings allow it.
    pub(super) fn notify(&self, kind: NotificationKind, key: &str, args: &[(&str, &str)]) {
        if !self.settings.notifications.allows(kind) {
            return;
        }
        let title = self.catalog.t(&format!("notify.{key}.title"));
        let body = self.catalog.t_args(&format!("notify.{key}.body"), args);
        self.notifications.show(title, body);
    }

    /// Shows an error message box, above `parent` when given.
    pub(super) fn error(&self, message: &str, parent: Option<&Window>) {
        dialog::error(&self.catalog.t("error.title"), message, parent);
    }
}
