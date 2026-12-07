//! Update checks: once at startup (a notification and a tray entry when a
//! newer version exists) and on demand from the tray (a message box with
//! the answer, whatever it is).
//!
//! Behaviour: docs/BEHAVIOUR.md § Update check. The tray menu also offers
//! the download while an update is pending (the notification may be
//! missed, and macOS does not report clicks on it).

use cloudshot::model::update::Status;
use cloudshot::settings::NotificationKind;
use winit::event_loop::EventLoopProxy;

use super::{App, AppEvent};
use crate::actions::dialog;
use crate::actions::update::{self, UpdateError};
use crate::platform;

/// Starts a check on a worker. Returns whether it started.
pub(super) fn start_check(proxy: &EventLoopProxy<AppEvent>, manual: bool) -> bool {
    let proxy = proxy.clone();
    let spawned = std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            let result = update::check();
            let _ = proxy.send_event(AppEvent::UpdateChecked { result, manual });
        });
    if let Err(e) = &spawned {
        tracing::warn!(error = %e, "cannot start the update check");
    }
    spawned.is_ok()
}

impl App {
    /// "Check for updates" in the tray. A second click while a check runs
    /// is ignored: its answer is on the way.
    pub(super) fn check_update(&mut self) {
        if self.checking_update {
            tracing::debug!("update check already running");
            return;
        }
        tracing::info!("update check requested");
        self.checking_update = start_check(&self.proxy, true);
        if !self.checking_update {
            self.update_check_failed();
        }
    }

    pub(super) fn update_checked(&mut self, result: Result<Status, UpdateError>, manual: bool) {
        if manual {
            self.checking_update = false;
        }
        let latest = match result {
            Ok(Status::Available { latest }) => latest,
            Ok(Status::UpToDate) => {
                tracing::info!("CloudShot is up to date");
                if manual {
                    let text = self.catalog.t_args(
                        "settings.about.up_to_date",
                        &[("current", env!("CARGO_PKG_VERSION"))],
                    );
                    dialog::info(&self.catalog.t("settings.about.check_title"), &text, None);
                }
                return;
            }
            // A failed startup check is only logged: nobody asked for it.
            Err(e) => {
                tracing::warn!(error = %e, "update check failed");
                if manual {
                    self.update_check_failed();
                }
                return;
            }
        };
        tracing::info!(%latest, "a newer version is available");
        if self.update.as_ref() != Some(&latest) {
            self.update = Some(latest.clone());
            self.create_tray();
        }
        if manual {
            // The user is waiting for this answer: a question box, not a
            // notification that may be turned off.
            let text = self.catalog.t_args(
                "settings.about.update_available",
                &[("latest", &latest), ("current", env!("CARGO_PKG_VERSION"))],
            );
            dialog::confirm(
                &self.catalog.t("settings.about.update_title"),
                &text,
                update::open_download_page,
            );
            return;
        }
        if !self.settings.notifications.allows(NotificationKind::Update) {
            return;
        }
        let title = self.catalog.t("notify.update.title");
        let key = if platform::notification_clicks() {
            "notify.update.body"
        } else {
            "notify.update.body_tray"
        };
        let body = self.catalog.t_args(key, &[("version", &latest)]);
        self.notifications
            .show_clickable(title, body, Box::new(update::open_download_page));
    }

    /// A manual check could not run or reach the server: said so, never
    /// "up to date".
    fn update_check_failed(&self) {
        dialog::error(
            &self.catalog.t("settings.about.check_title"),
            &self.catalog.t("settings.about.check_failed"),
            None,
        );
    }

    /// The tray label of the pending update, if any.
    pub(super) fn update_label(&self) -> Option<String> {
        self.update
            .as_ref()
            .map(|v| self.catalog.t_args("tray.update", &[("version", v)]))
    }
}
