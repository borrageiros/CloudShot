//! Translation section of the General tab: the target language and the
//! downloaded models, each with its size and a delete button.
//!
//! Listing and deleting touch the disk, so both run on a worker thread;
//! the list is refreshed after every delete.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use cloudshot::model::translate::Pair;
use eframe::egui;

use super::{SettingsApp, section};
use crate::actions::translate;
use crate::translate_ui::{language_name, languages_by_name};

/// What the worker found.
type Listing = Result<Vec<(Pair, u64)>, ()>;

/// The downloaded models, as last read from disk.
pub(super) struct Models {
    dir: PathBuf,
    pairs: Vec<(Pair, u64)>,
    /// The folder could not be read, or a delete failed.
    failed: bool,
    pending: Option<Receiver<Listing>>,
}

impl Models {
    /// Starts reading the models in `dir`.
    pub(super) fn new(dir: PathBuf) -> Self {
        let mut models = Self {
            dir,
            pairs: Vec::new(),
            failed: false,
            pending: None,
        };
        models.refresh(None, None);
        models
    }

    /// Deletes `remove` when given, then lists the folder again.
    fn refresh(&mut self, remove: Option<Pair>, ctx: Option<egui::Context>) {
        let (tx, rx) = mpsc::channel();
        let dir = self.dir.clone();
        let work = move || {
            let mut ok = true;
            if let Some(pair) = remove {
                match translate::remove(&dir, pair) {
                    Ok(()) => tracing::info!(pair = %pair.name(), "translation model deleted"),
                    Err(e) => {
                        tracing::warn!(pair = %pair.name(), error = %e, "cannot delete the model");
                        ok = false;
                    }
                }
            }
            let listing = match translate::installed_pairs(&dir) {
                Ok(pairs) if ok => Ok(pairs),
                Ok(_) => Err(()),
                Err(e) => {
                    tracing::warn!(error = %e, "cannot list the translation models");
                    Err(())
                }
            };
            let _ = tx.send(listing);
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        };
        match std::thread::Builder::new()
            .name("translation-models".into())
            .spawn(work)
        {
            Ok(_) => self.pending = Some(rx),
            Err(e) => {
                tracing::warn!(error = %e, "cannot start the models thread");
                self.failed = true;
            }
        }
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(listing) => {
                self.pending = None;
                self.failed = listing.is_err();
                if let Ok(pairs) = listing {
                    self.pairs = pairs;
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                self.failed = true;
            }
        }
    }
}

/// Draws the section.
pub(super) fn show(app: &mut SettingsApp, ui: &mut egui::Ui) {
    let t = |key: &str| app.catalog.t(&format!("settings.translation.{key}"));
    app.models.poll();
    let mut remove = None;
    section(ui, &t("title"), &t("hint"), |ui| {
        ui.horizontal(|ui| {
            ui.label(t("target"));
            let target = &mut app.edited.translate_to;
            egui::ComboBox::from_id_salt("translate_to")
                .selected_text(language_name(&app.catalog, *target))
                .show_ui(ui, |ui| {
                    for l in languages_by_name(&app.catalog, &[*target]) {
                        ui.selectable_value(target, l, language_name(&app.catalog, l));
                    }
                });
        });
        ui.add_space(4.0);
        ui.label(t("models"));
        let models = &app.models;
        if models.pairs.is_empty() && models.pending.is_none() {
            ui.weak(t("no_models"));
        }
        egui::Grid::new("translation_models")
            .num_columns(3)
            .spacing([16.0, 4.0])
            .show(ui, |ui| {
                for &(pair, size) in &models.pairs {
                    ui.label(format!(
                        "{} → {}",
                        language_name(&app.catalog, pair.from),
                        language_name(&app.catalog, pair.to)
                    ));
                    ui.label(
                        app.catalog
                            .t_args("settings.translation.size", &[("size", &megabytes(size))]),
                    );
                    let idle = models.pending.is_none();
                    if ui
                        .add_enabled(idle, egui::Button::new(t("delete")))
                        .clicked()
                    {
                        remove = Some(pair);
                    }
                    ui.end_row();
                }
            });
        if models.failed {
            ui.colored_label(ui.visuals().error_fg_color, t("error"));
        }
    });
    if let Some(pair) = remove {
        app.models.refresh(Some(pair), Some(ui.ctx().clone()));
    } else if app.models.pending.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// Bytes as whole megabytes (at least 1 for a non-empty file).
fn megabytes(bytes: u64) -> String {
    bytes.div_ceil(1_000_000).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_whole_megabytes_rounded_up() {
        assert_eq!(megabytes(0), "0");
        assert_eq!(megabytes(1), "1");
        assert_eq!(megabytes(37_000_000), "37");
        assert_eq!(megabytes(37_000_001), "38");
    }
}
