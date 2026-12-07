//! Upload from the overlay (qu.ax or SCP, per the settings): start it,
//! then copy the link, notify or explain the failure.
//!
//! Behaviour: docs/BEHAVIOUR.md § Actions, Upload.

use cloudshot::model::quax::Refusal;
use cloudshot::model::scp::AuthHint;
use cloudshot::settings::{NotificationKind, UploadProvider};

use super::{App, outcome_sink};
use crate::actions::clipboard::Content;
use crate::actions::quax::{self, QuaxError};
use crate::actions::scp::{self, ScpError};
use crate::actions::{Copied, UploadError, dialog};
use crate::i18n::Catalog;

impl App {
    /// Exports the selection with annotations, closes the overlay and
    /// uploads in the background.
    pub(super) fn upload(&mut self) {
        let Some(session) = &self.overlay else { return };
        if !self.settings.upload_ready() {
            // The overlay stays open behind the message, so the capture is
            // not lost.
            dialog::error(
                &self.catalog.t("upload.error_title"),
                &self.catalog.t("scp.not_configured"),
                session.main_window(),
            );
            return;
        }
        let Some(image) = session.export(true) else {
            return;
        };
        self.close_overlay();
        let file_name = cloudshot::model::output::upload_file_name(crate::actions::now());
        let sink = outcome_sink(&self.proxy);
        tracing::info!(provider = ?self.settings.upload_provider, file_name, "upload started");
        match self.settings.upload_provider {
            UploadProvider::Quax => {
                let expiry = self.settings.quax_expiry;
                quax::run(
                    quax::Request {
                        image,
                        file_name,
                        expiry,
                    },
                    sink,
                );
            }
            UploadProvider::Scp => {
                let settings = self.settings.scp.clone();
                scp::run(
                    scp::Request {
                        image,
                        file_name,
                        settings,
                    },
                    sink,
                );
            }
        }
    }

    /// The upload worker finished successfully.
    ///
    /// The notification says the link was copied only when it was.
    pub(super) fn uploaded(&self, file_name: String, link: Option<String>) {
        tracing::info!(file_name, link = link.is_some(), "upload finished");
        match link {
            Some(link) => self.copy(Content::Text(link), Copied::UploadLink { file_name }),
            None => self.notify(NotificationKind::Scp, "scp", &[("file", &file_name)]),
        }
    }

    /// The link to `file_name` is on the clipboard.
    pub(super) fn upload_link_copied(&self, file_name: &str) {
        self.notify(NotificationKind::Scp, "scp_link", &[("file", file_name)]);
    }

    /// A failed upload always shows a message box, whatever the
    /// notification settings: the capture did not reach the server.
    pub(super) fn upload_failed(&self, error: &UploadError) {
        let text = match error {
            UploadError::Scp(e) => {
                let detail = scp_message(&self.catalog, e);
                self.catalog.t_args("scp.error", &[("detail", &detail)])
            }
            UploadError::Quax(e) => quax_message(&self.catalog, e),
        };
        dialog::error(&self.catalog.t("upload.error_title"), &text, None);
    }
}

/// The localised explanation of a qu.ax failure.
fn quax_message(catalog: &Catalog, error: &QuaxError) -> String {
    match error {
        QuaxError::Network(_) => catalog.t("upload.quax_network"),
        QuaxError::Refused(Refusal::Status(_, text) | Refusal::NoLink(text))
            if !text.is_empty() =>
        {
            catalog.t_args("upload.quax_refused", &[("message", text)])
        }
        QuaxError::Refused(_) | QuaxError::Encode(_) => catalog.t("upload.quax_failed"),
    }
}

/// The localised explanation of `error`, with its hints as paragraphs.
fn scp_message(catalog: &Catalog, error: &ScpError) -> String {
    let path_message = |key: &str, path: &std::path::Path| {
        catalog.t_args(key, &[("path", &path.display().to_string())])
    };
    match error {
        ScpError::Destination => catalog.t("scp.destination"),
        ScpError::RemotePath => catalog.t("scp.remote_path"),
        ScpError::KeyMissing(p) => path_message("scp.key_missing", p),
        ScpError::KeyUnreadable(p) => path_message("scp.key_unreadable", p),
        ScpError::KeyPassphrase(p) => path_message("scp.key_passphrase", p),
        ScpError::Connect { host, port } => catalog.t_args(
            "scp.connect",
            &[("host", host), ("port", &port.to_string())],
        ),
        ScpError::HostKeyChanged { host } => {
            catalog.t_args("scp.host_key_changed", &[("host", host)])
        }
        ScpError::Auth { user, host, hints } => {
            let mut paragraphs =
                vec![catalog.t_args("scp.auth", &[("user", user), ("host", host)])];
            paragraphs.extend(hints.iter().map(|hint| match hint {
                AuthHint::ResolvedFrom(alias) => {
                    catalog.t_args("scp.hint_resolved", &[("alias", alias)])
                }
                AuthHint::UseUserAtHost => catalog.t("scp.hint_user"),
                AuthHint::SetPassphrase => catalog.t("scp.hint_passphrase"),
            }));
            paragraphs.join("\n\n")
        }
        ScpError::Remote(message) => catalog.t_args("scp.remote", &[("message", message)]),
        ScpError::Timeout => catalog.t("scp.timeout"),
        ScpError::Failed(_) => catalog.t("scp.failed"),
    }
}
