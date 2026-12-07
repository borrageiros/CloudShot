//! Logs tab: level, kept days and folder, "Open folder" and "Delete logs",
//! and the log viewer below them.
//!
//! Behaviour: docs/BEHAVIOUR.md § Logs. The settings apply when saved; the
//! buttons and the viewer act on the folder the app writes to now.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use cloudshot::settings::{LOG_KEEP_DAYS_RANGE, LogLevel};
use eframe::egui;

use super::log_viewer::Viewer;
use super::{SettingsApp, section};
use crate::actions::logs;
use crate::app::logging;
use crate::platform;

/// State of the tab.
pub(super) struct LogsTab {
    /// The folder the app writes to (from the settings as loaded).
    dir: PathBuf,
    /// The default folder, shown when none is set.
    default_dir: PathBuf,
    viewer: Viewer,
    confirm_delete: bool,
    deleting: Option<Receiver<Result<usize, ()>>>,
    /// The result of the last button: text and whether it is an error.
    status: Option<(String, bool)>,
}

impl LogsTab {
    /// The tab for logs written to `dir`, `default_dir` when unset.
    pub(super) fn new(dir: PathBuf, default_dir: PathBuf) -> Self {
        Self {
            dir,
            default_dir,
            viewer: Viewer::default(),
            confirm_delete: false,
            deleting: None,
            status: None,
        }
    }

    fn poll(&mut self, app_catalog: &crate::i18n::Catalog) {
        let Some(rx) = &self.deleting else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(()),
        };
        self.deleting = None;
        self.status = Some(match result {
            Ok(n) => (
                app_catalog.t_args("settings.logs.deleted", &[("count", &n.to_string())]),
                false,
            ),
            Err(()) => (app_catalog.t("settings.logs.delete_failed"), true),
        });
        self.viewer.reload(&self.dir);
    }

    fn delete(&mut self) {
        let (tx, rx) = mpsc::channel();
        let dir = self.dir.clone();
        let spawned = std::thread::Builder::new()
            .name("delete-logs".into())
            .spawn(move || {
                let result = logs::delete_all(&dir).map_err(|e| {
                    tracing::warn!(dir = %dir.display(), error = %e, "cannot delete the logs");
                });
                if let Ok(n) = result {
                    tracing::info!(files = n, "logs deleted");
                }
                let _ = tx.send(result);
            });
        match spawned {
            Ok(_) => self.deleting = Some(rx),
            Err(e) => tracing::warn!(error = %e, "cannot start the delete thread"),
        }
    }

    /// Opens the folder in the file manager, creating it first so the
    /// file manager does not fall back to another folder.
    fn open_folder(&self) {
        let dir = self.dir.clone();
        let spawned = std::thread::Builder::new()
            .name("open-log-folder".into())
            .spawn(move || {
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = platform::open_folder(&dir) {
                    tracing::warn!(dir = %dir.display(), error = %e, "cannot open the log folder");
                }
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "cannot start the open-folder thread");
        }
    }
}

pub(super) fn show(app: &mut SettingsApp, ui: &mut egui::Ui) {
    let catalog = &app.catalog;
    let t = |key: &str| catalog.t(&format!("settings.logs.{key}"));
    let tab = &mut app.logs;
    tab.poll(catalog);
    if tab.deleting.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let log = &mut app.edited.log;

    section(ui, &t("settings"), &t("settings_hint"), |ui| {
        egui::Grid::new("log_settings")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(t("level"));
                let name = |l: LogLevel| t(&format!("level_{}", l.name()));
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!logging::level_from_env(), |ui| {
                        egui::ComboBox::from_id_salt("log_level")
                            .selected_text(name(log.level))
                            .show_ui(ui, |ui| {
                                for l in LogLevel::ALL {
                                    ui.selectable_value(&mut log.level, l, name(l));
                                }
                            });
                    });
                    if logging::level_from_env() {
                        ui.weak(t("level_env"));
                    }
                });
                ui.end_row();
                ui.label(t("keep_days"));
                ui.add(
                    egui::DragValue::new(&mut log.keep_days)
                        .range(LOG_KEEP_DAYS_RANGE)
                        .suffix(t("days_suffix")),
                );
                ui.end_row();
                ui.label(t("folder"));
                ui.horizontal(|ui| {
                    let default = tab.default_dir.display().to_string();
                    ui.add(
                        egui::TextEdit::singleline(&mut log.folder)
                            .hint_text(default)
                            .desired_width(240.0),
                    );
                    if ui.button(t("browse")).clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        log.folder = path.display().to_string();
                    }
                    if ui
                        .add_enabled(!log.folder.is_empty(), egui::Button::new(t("default")))
                        .clicked()
                    {
                        log.folder.clear();
                    }
                });
                ui.end_row();
            });
    });

    section(ui, &t("files"), &t("files_hint"), |ui| {
        ui.weak(tab.dir.display().to_string());
        ui.horizontal(|ui| {
            if ui.button(t("open_folder")).clicked() {
                tab.open_folder();
            }
            if ui
                .add_enabled(tab.deleting.is_none(), egui::Button::new(t("delete")))
                .clicked()
            {
                tab.confirm_delete = true;
            }
            if let Some((text, error)) = &tab.status {
                let text = egui::RichText::new(text);
                ui.label(if *error {
                    text.color(ui.visuals().error_fg_color)
                } else {
                    text
                });
            }
        });
    });

    ui.add_space(8.0);
    ui.label(egui::RichText::new(t("viewer")).strong().size(15.0));
    ui.add_space(4.0);
    tab.viewer.show(ui, catalog, &tab.dir);
}

/// "Delete every log file?" with Yes / No.
pub(super) fn delete_dialog(app: &mut SettingsApp, ctx: &egui::Context) {
    if !app.logs.confirm_delete {
        return;
    }
    let t = |key: &str| app.catalog.t(&format!("settings.logs.{key}"));
    let mut close = false;
    let mut delete = false;
    let modal = egui::Modal::new(egui::Id::unique("delete_logs")).show(ctx, |ui| {
        ui.heading(t("delete_title"));
        ui.label(t("delete_question"));
        ui.horizontal(|ui| {
            if ui.button(app.catalog.t("settings.yes")).clicked() {
                delete = true;
            }
            if ui.button(app.catalog.t("settings.no")).clicked() {
                close = true;
            }
        });
    });
    if delete {
        app.logs.delete();
    }
    if delete || close || modal.should_close() {
        app.logs.confirm_delete = false;
    }
}
