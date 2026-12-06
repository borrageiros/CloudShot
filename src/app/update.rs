//! Update check at startup: one request on a worker, then a notification
//! and a tray entry when a newer version exists.
//!
//! The tray menu also offers the download while an update is pending (the
//! notification may be missed, and macOS does not report clicks on it).

use cloudshot::model::update::Status;
use cloudshot::settings::NotificationKind;
use winit::event_loop::EventLoopProxy;

use super::{App, AppEvent};
use crate::actions::update::{self, UpdateError};
use crate::platform;

/// The app checks once, at startup.
pub(super) fn start_check(proxy: &EventLoopProxy<AppEvent>) {
    let proxy = proxy.clone();
    let spawned = std::thread::Builder::new()
        .name("update-check".into())
        .spawn(move || {
            let _ = proxy.send_event(AppEvent::UpdateChecked(update::check()));
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "cannot start the update check");
    }
}

impl App {
    pub(super) fn update_checked(&mut self, result: Result<Status, UpdateError>) {
        let latest = match result {
            Ok(Status::Available { latest }) => latest,
            Ok(Status::UpToDate) => {
                tracing::info!("CloudShot is up to date");
                return;
            }
            // A failed startup check is only logged: nobody asked for it.
            Err(e) => {
                tracing::warn!(error = %e, "update check failed");
                return;
            }
        };
        tracing::info!(%latest, "a newer version is available");
        self.update = Some(latest.clone());
        self.create_tray();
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

    /// The tray label of the pending update, if any.
    pub(super) fn update_label(&self) -> Option<String> {
        self.update
            .as_ref()
            .map(|v| self.catalog.t_args("tray.update", &[("version", v)]))
    }
}
