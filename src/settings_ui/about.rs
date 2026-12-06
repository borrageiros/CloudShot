//! About tab: version, description, links, licence and the manual update
//! check.
//!
//! The check's answers are shown in egui modals.

use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use chrono::Datelike;
use cloudshot::model::update::Status;
use eframe::egui::{self, RichText};

use super::SettingsApp;
use crate::actions::update::{self, UpdateError};

const GITHUB_URL: &str = "https://github.com/borrageiros/CloudShot";
const WEBSITE_URL: &str = "https://borrageiros.com";

/// The "Check for updates" button.
#[derive(Default)]
pub(super) enum UpdateCheck {
    /// Not running.
    #[default]
    Idle,
    /// Waiting for the worker.
    Checking(Receiver<Result<Status, UpdateError>>),
    /// The answer, shown in a modal until dismissed.
    Done(Result<Status, UpdateError>),
}

impl UpdateCheck {
    /// Starts the request on a worker thread.
    fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let _ = tx.send(update::check());
            });
        match spawned {
            Ok(_) => Self::Checking(rx),
            Err(e) => {
                tracing::warn!(error = %e, "cannot start the update check");
                Self::Done(Err(UpdateError::Network(e.to_string())))
            }
        }
    }

    /// Picks up the worker's answer.
    fn poll(&mut self) {
        if let Self::Checking(rx) = self {
            match rx.try_recv() {
                Ok(result) => {
                    if let Err(e) = &result {
                        tracing::warn!(error = %e, "update check failed");
                    }
                    *self = Self::Done(result);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    *self = Self::Done(Err(UpdateError::Network("worker stopped".into())));
                }
            }
        }
    }
}

pub(super) fn show(app: &mut SettingsApp, ui: &mut egui::Ui) {
    let c = &app.catalog;
    ui.add_space(16.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(c.t("app.name")).size(26.0).strong());
        ui.label(c.t_args(
            "settings.about.version",
            &[("version", env!("CARGO_PKG_VERSION"))],
        ));
        ui.add_space(8.0);
        ui.label(c.t("settings.about.description"));
        ui.add_space(16.0);
        let checking = matches!(app.update_check, UpdateCheck::Checking(_));
        let label = if checking {
            c.t("settings.about.checking")
        } else {
            c.t("settings.about.check")
        };
        if ui
            .add_enabled(!checking, egui::Button::new(label))
            .clicked()
        {
            app.update_check = UpdateCheck::start();
        }
        ui.add_space(16.0);
        ui.hyperlink_to(c.t("settings.about.github"), GITHUB_URL);
        ui.hyperlink_to(c.t("settings.about.website"), WEBSITE_URL);
        ui.hyperlink_to(
            c.t("settings.about.download"),
            cloudshot::model::update::DOWNLOAD_PAGE_URL,
        );
        ui.add_space(16.0);
        let year = chrono::Local::now().year().to_string();
        ui.weak(c.t_args("settings.about.copyright", &[("year", &year)]));
        ui.weak(c.t("settings.about.license"));
    });
}

/// Polls the check and shows its answer. Runs every frame, whatever the
/// tab, so the answer is not lost when the user switches tabs.
pub(super) fn update_dialog(app: &mut SettingsApp, ctx: &egui::Context) {
    app.update_check.poll();
    let result = match &app.update_check {
        UpdateCheck::Idle => return,
        UpdateCheck::Checking(_) => {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        UpdateCheck::Done(result) => result,
    };
    let c = &app.catalog;
    let current = env!("CARGO_PKG_VERSION");
    let (title, text, latest) = match result {
        Ok(Status::Available { latest }) => (
            c.t("settings.about.update_title"),
            c.t_args(
                "settings.about.update_available",
                &[("latest", latest), ("current", current)],
            ),
            true,
        ),
        Ok(Status::UpToDate) => (
            c.t("settings.about.check_title"),
            c.t_args("settings.about.up_to_date", &[("current", current)]),
            false,
        ),
        // A failed check says so: claiming "up to date" would hide a
        // network or server problem.
        Err(_) => (
            c.t("settings.about.check_title"),
            c.t("settings.about.check_failed"),
            false,
        ),
    };
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::unique("update-check")).show(ctx, |ui| {
        ui.heading(title);
        ui.label(text);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if latest {
                if ui.button(c.t("settings.yes")).clicked() {
                    update::open_download_page();
                    close = true;
                }
                if ui.button(c.t("settings.no")).clicked() {
                    close = true;
                }
            } else if ui.button(c.t("settings.about.ok")).clicked() {
                close = true;
            }
        });
    });
    if close || modal.should_close() {
        app.update_check = UpdateCheck::Idle;
    }
}
