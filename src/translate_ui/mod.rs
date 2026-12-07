//! The translation window (`cloudshot --translate`), an egui app in its
//! own process: the text read from standard input next to its translation.
//!
//! Behaviour: docs/BEHAVIOUR.md § Translation. The original is editable and
//! translated again once the user stops typing; languages can be changed
//! or swapped. Downloads and translation run on [`worker::Worker`].

mod worker;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cloudshot::model::translate::{self, Language};
use eframe::egui::{self, RichText};

use crate::actions::translate::{Progress, TranslateError};
use crate::app::store::{self, Paths};
use crate::i18n::Catalog;
use worker::{Event, Job, Worker};

/// Window size in logical pixels.
const SIZE: [f32; 2] = [820.0, 480.0];

/// How long after the last keystroke the original is translated again.
const EDIT_DELAY: Duration = Duration::from_millis(600);

/// Opens the window for `text` and returns when it closes.
pub(crate) fn run(paths: &Paths, text: String) -> ExitCode {
    let settings = store::load(&paths.settings);
    let catalog = crate::app::catalog_for(&settings);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(catalog.t("translate.title"))
        .with_inner_size(SIZE)
        .with_min_inner_size([480.0, 300.0]);
    match eframe::icon_data::from_png_bytes(crate::app::ICON_PNG) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(e) => tracing::debug!(error = %e, "no window icon"),
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let to = settings.translate_to;
    let from = translate::source_language(&text, &settings.ocr_languages, to);
    let detected = translate::detect(&text).is_some();
    tracing::info!(
        from = from.code(),
        to = to.code(),
        detected,
        chars = text.chars().count(),
        "translation window"
    );
    let models = paths.translation.clone();
    let created = eframe::run_native(
        "CloudShot",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_fonts(fonts());
            let ctx = cc.egui_ctx.clone();
            let worker = Worker::start(models.clone(), move || ctx.request_repaint())
                .map_err(|e| tracing::error!(error = %e, "cannot start the translation thread"))
                .ok();
            let mut app = TranslateApp {
                catalog,
                languages: Vec::new(),
                from,
                to,
                detected,
                original: text,
                translation: String::new(),
                worker,
                models,
                next_id: 0,
                pending: None,
                status: Status::Idle,
                edited_at: None,
            };
            app.languages = app.sorted_languages();
            app.submit();
            Ok(Box::new(app))
        }),
    );
    match created {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "cannot open the translation window");
            ExitCode::FAILURE
        }
    }
}

/// egui's fonts with two fallbacks for the proportional text: the bundled
/// Noto Sans (egui's own font lacks a few Latin letters, Azerbaijani `ə`),
/// then egui's monospace font, the one of them with arrows (`→`). The
/// settings window uses them too (language names, model pairs).
pub(crate) fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "noto".into(),
        Arc::new(egui::FontData::from_static(cloudshot::font::bytes())),
    );
    let monospace = fonts
        .families
        .get(&egui::FontFamily::Monospace)
        .and_then(|f| f.first().cloned());
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("noto".into());
    }
    if let Some(name) = monospace {
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push(name);
    }
    fonts
}

/// The line under the texts.
enum Status {
    Idle,
    Downloading(Progress),
    Translating,
    Copied,
    Failed(String),
}

struct TranslateApp {
    catalog: Catalog,
    /// The languages offered, by localised name.
    languages: Vec<Language>,
    from: Language,
    to: Language,
    /// The source language is the detector's guess (not chosen).
    detected: bool,
    original: String,
    translation: String,
    worker: Option<Worker>,
    models: PathBuf,
    next_id: u64,
    /// The job whose answer is awaited.
    pending: Option<u64>,
    status: Status,
    /// When the original was last edited, until it is translated again.
    edited_at: Option<Instant>,
}

impl TranslateApp {
    fn t(&self, key: &str) -> String {
        self.catalog.t(key)
    }

    fn name(&self, language: Language) -> String {
        language_name(&self.catalog, language)
    }

    /// The offered languages plus the current ones (a detected language
    /// without a model still shows), sorted by name.
    fn sorted_languages(&self) -> Vec<Language> {
        languages_by_name(&self.catalog, &[self.from, self.to])
    }

    /// Translates the original as it is now.
    fn submit(&mut self) {
        self.edited_at = None;
        if self.original.trim().is_empty() {
            self.translation.clear();
            self.pending = None;
            self.status = Status::Idle;
            return;
        }
        let Some(worker) = &self.worker else {
            self.status = Status::Failed(self.t("translate.error_engine"));
            return;
        };
        self.next_id += 1;
        self.pending = Some(self.next_id);
        self.status = Status::Translating;
        worker.send(Job {
            id: self.next_id,
            from: self.from,
            to: self.to,
            text: self.original.clone(),
        });
    }

    fn poll(&mut self) {
        let events: Vec<Event> = match &self.worker {
            Some(w) => w.events.try_iter().collect(),
            None => return,
        };
        for event in events {
            match event {
                Event::Downloading(id, p) if Some(id) == self.pending => {
                    self.status = Status::Downloading(p);
                }
                Event::Translating(id) if Some(id) == self.pending => {
                    self.status = Status::Translating;
                }
                Event::Done(id, text) if Some(id) == self.pending => {
                    self.translation = text;
                    self.pending = None;
                    self.status = Status::Idle;
                }
                Event::Failed(id, e) if Some(id) == self.pending => {
                    self.pending = None;
                    self.status = Status::Failed(self.error_text(&e));
                }
                _ => {}
            }
        }
    }

    fn error_text(&self, error: &TranslateError) -> String {
        match error {
            TranslateError::Unavailable(pair) => self.catalog.t_args(
                "translate.error_unavailable",
                &[("from", &self.name(pair.from)), ("to", &self.name(pair.to))],
            ),
            TranslateError::Network(_) => self.t("translate.error_network"),
            TranslateError::Corrupt(_) => self.t("translate.error_corrupt"),
            TranslateError::Storage(_) => self.catalog.t_args(
                "translate.error_storage",
                &[("path", &self.models.display().to_string())],
            ),
            TranslateError::Engine(_) => self.t("translate.error_engine"),
        }
    }

    fn status_text(&self) -> Option<(String, bool)> {
        let mb = |bytes: u64| format!("{:.1}", bytes as f64 / 1_000_000.0);
        Some(match &self.status {
            Status::Idle if self.original.trim().is_empty() => (self.t("translate.empty"), false),
            Status::Idle if self.from == self.to => (
                self.catalog.t_args(
                    "translate.same_language",
                    &[("language", &self.name(self.from))],
                ),
                false,
            ),
            Status::Idle => return None,
            Status::Downloading(p) => (
                self.catalog.t_args(
                    "translate.downloading",
                    &[
                        ("from", &self.name(p.pair.from)),
                        ("to", &self.name(p.pair.to)),
                        ("done", &mb(p.done)),
                        ("total", &mb(p.total)),
                    ],
                ),
                false,
            ),
            Status::Translating => (self.t("translate.translating"), false),
            Status::Copied => (self.t("translate.copied"), false),
            Status::Failed(text) => (text.clone(), true),
        })
    }

    /// A language picker; returns whether the choice changed.
    fn picker(&self, ui: &mut egui::Ui, id: &str, value: &mut Language) -> bool {
        let before = *value;
        egui::ComboBox::from_id_salt(id)
            .selected_text(self.name(*value))
            .width(170.0)
            .show_ui(ui, |ui| {
                for &l in &self.languages {
                    ui.selectable_value(value, l, self.name(l));
                }
            });
        *value != before
    }

    fn languages_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let mut from = self.from;
            if self.picker(ui, "from", &mut from) {
                self.from = from;
                self.detected = false;
                self.submit();
            }
            if self.detected {
                ui.weak(self.t("translate.detected"));
            }
            if ui
                // egui's monospace font has the arrow; its proportional one does not.
                .button(RichText::new("⇄").monospace())
                .on_hover_text(self.t("translate.swap"))
                .clicked()
            {
                std::mem::swap(&mut self.from, &mut self.to);
                self.detected = false;
                if !self.translation.is_empty() {
                    self.original = std::mem::take(&mut self.translation);
                }
                self.submit();
            }
            let mut to = self.to;
            if self.picker(ui, "to", &mut to) {
                self.to = to;
                self.submit();
            }
        });
    }

    fn texts(&mut self, ui: &mut egui::Ui) {
        let height = ui.available_height();
        let original_label = self.t("translate.original");
        let translation_label = self.t("translate.translation");
        let hint = self.t("translate.hint");
        ui.columns(2, |cols| {
            if let Some(ui) = cols.get_mut(0) {
                ui.label(RichText::new(original_label).strong());
                egui::ScrollArea::vertical()
                    .id_salt("original")
                    .max_height(height - 24.0)
                    .show(ui, |ui| {
                        let edit = ui.add_sized(
                            [ui.available_width(), height - 30.0],
                            egui::TextEdit::multiline(&mut self.original).hint_text(hint),
                        );
                        if edit.changed() {
                            self.edited_at = Some(Instant::now());
                        }
                    });
            }
            if let Some(ui) = cols.get_mut(1) {
                ui.label(RichText::new(translation_label).strong());
                egui::ScrollArea::vertical()
                    .id_salt("translation")
                    .max_height(height - 24.0)
                    .show(ui, |ui| {
                        ui.add_sized(
                            [ui.available_width(), height - 30.0],
                            egui::TextEdit::multiline(&mut self.translation.as_str())
                                .background_color(ui.visuals().extreme_bg_color),
                        );
                    });
            }
        });
    }

    fn buttons(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let copy_translation = ui.add_enabled(
                !self.translation.is_empty(),
                egui::Button::new(self.t("translate.copy_translation")),
            );
            if copy_translation.clicked() {
                ui.ctx().copy_text(self.translation.clone());
                self.status = Status::Copied;
            }
            let copy_original = ui.add_enabled(
                !self.original.is_empty(),
                egui::Button::new(self.t("translate.copy_original")),
            );
            if copy_original.clicked() {
                ui.ctx().copy_text(self.original.clone());
                self.status = Status::Copied;
            }
            if matches!(self.status, Status::Downloading(_) | Status::Translating) {
                ui.spinner();
            }
            if let Some((text, error)) = self.status_text() {
                let text = RichText::new(text);
                ui.label(if error {
                    text.color(ui.visuals().error_fg_color)
                } else {
                    text
                });
            }
        });
    }
}

impl eframe::App for TranslateApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        if let Some(at) = self.edited_at {
            let left = EDIT_DELAY.saturating_sub(at.elapsed());
            if left.is_zero() {
                self.submit();
            } else {
                ui.ctx().request_repaint_after(left);
            }
        }
        egui::Panel::top("languages").show(ui, |ui| {
            ui.add_space(6.0);
            self.languages_bar(ui);
            ui.add_space(6.0);
        });
        egui::Panel::bottom("buttons").show(ui, |ui| {
            ui.add_space(6.0);
            self.buttons(ui);
            ui.add_space(6.0);
        });
        egui::CentralPanel::default().show(ui, |ui| self.texts(ui));
    }
}

/// The languages with models plus `current`, sorted by their localised
/// name.
pub(crate) fn languages_by_name(catalog: &Catalog, current: &[Language]) -> Vec<Language> {
    let mut list = crate::actions::translate::offered_languages();
    for l in current {
        if !list.contains(l) {
            list.push(*l);
        }
    }
    list.sort_by_key(|&l| language_name(catalog, l).to_lowercase());
    list
}

/// The localised name of `language`.
pub(crate) fn language_name(catalog: &Catalog, language: Language) -> String {
    catalog.t(&format!("languages.{}", language.code()))
}
