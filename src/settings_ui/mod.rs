//! The settings window (`cloudshot --settings`), an egui app in its own
//! process.
//!
//! The window edits a copy of the
//! settings; Save validates, writes `settings.toml` and the SCP passphrase
//! (OS keychain), tells the running app to apply them, then closes.
//!
//! "Reset" only changes the copy being edited, so Cancel still discards
//! it: nothing reaches the running app before Save.

mod about;
mod general;
mod keys;
mod log_viewer;
mod logs;
mod notifications;
mod scp;
mod shortcuts;
mod translation;

use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver};

use cloudshot::model::shortcuts::Action;
use cloudshot::settings::Settings;
use eframe::egui::{self, RichText};

use crate::actions::scp::{PASSPHRASE_LABEL, PASSPHRASE_SECRET};
use crate::app::instance::{self, Request};
use crate::app::store::{self, Paths};
use crate::i18n::Catalog;
use crate::platform;

/// Window size in logical pixels: every tab fits without scrolling.
const SIZE: [f32; 2] = [560.0, 700.0];

/// Opens the window and returns when it closes.
pub(crate) fn run(paths: &Paths) -> ExitCode {
    let settings = store::load(&paths.settings);
    let catalog = crate::app::catalog_for(&settings);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(catalog.t("settings.title"))
        .with_inner_size(SIZE)
        .with_min_inner_size([480.0, 420.0]);
    match eframe::icon_data::from_png_bytes(crate::app::ICON_PNG) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(e) => tracing::debug!(error = %e, "no window icon"),
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let app = SettingsApp::new(paths.clone(), settings, catalog);
    let create = |cc: &eframe::CreationContext<'_>| {
        cc.egui_ctx.set_fonts(crate::translate_ui::fonts());
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    match eframe::run_native("CloudShot", options, Box::new(create)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "cannot open the settings window");
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    General,
    Shortcuts,
    Scp,
    Notifications,
    Logs,
    About,
}

impl Tab {
    const ALL: [Tab; 6] = [
        Tab::General,
        Tab::Shortcuts,
        Tab::Scp,
        Tab::Notifications,
        Tab::Logs,
        Tab::About,
    ];

    const fn key(self) -> &'static str {
        match self {
            Tab::General => "settings.tab_general",
            Tab::Shortcuts => "settings.tab_shortcuts",
            Tab::Scp => "settings.tab_scp",
            Tab::Notifications => "settings.tab_notifications",
            Tab::Logs => "settings.tab_logs",
            Tab::About => "settings.tab_about",
        }
    }
}

/// The passphrase field: read from the keychain on a worker, because the
/// keychain may ask the user to unlock it.
enum Passphrase {
    Loading(Receiver<Option<String>>),
    Loaded {
        /// What the keychain holds.
        stored: Option<String>,
        /// What the field shows.
        edited: String,
    },
}

impl Passphrase {
    fn load() -> Self {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("read-passphrase".into())
            .spawn(move || {
                let value = platform::read_secret(PASSPHRASE_SECRET).unwrap_or_else(|e| {
                    tracing::warn!(error = %e, "cannot read the SCP passphrase");
                    None
                });
                let _ = tx.send(value);
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "cannot start the keychain thread");
        }
        Self::Loading(rx)
    }

    fn poll(&mut self) {
        if let Self::Loading(rx) = self
            && let Ok(stored) = rx.try_recv()
        {
            let edited = stored.clone().unwrap_or_default();
            *self = Self::Loaded { stored, edited };
        }
    }
}

/// A line shown above the buttons.
struct Message {
    text: String,
    error: bool,
}

/// Window state.
pub(crate) struct SettingsApp {
    paths: Paths,
    catalog: Catalog,
    edited: Settings,
    tab: Tab,
    /// Shortcut being recorded.
    recording: Option<Action>,
    passphrase: Passphrase,
    show_passphrase: bool,
    /// The OCR languages as typed (`spa, eng`).
    ocr_text: String,
    confirm_reset: bool,
    message: Option<Message>,
    update_check: about::UpdateCheck,
    logs: logs::LogsTab,
    models: translation::Models,
}

impl SettingsApp {
    fn new(paths: Paths, settings: Settings, catalog: Catalog) -> Self {
        let log_dir = crate::app::logging::folder(&paths.logs, &settings.log);
        Self {
            logs: logs::LogsTab::new(log_dir, paths.logs.clone()),
            models: translation::Models::new(paths.translation.clone()),
            paths,
            catalog,
            ocr_text: settings.ocr_languages.join(", "),
            edited: settings,
            tab: Tab::General,
            recording: None,
            passphrase: Passphrase::load(),
            show_passphrase: false,
            confirm_reset: false,
            message: None,
            update_check: about::UpdateCheck::default(),
        }
    }

    fn t(&self, key: &str) -> String {
        self.catalog.t(key)
    }

    fn error(&mut self, text: String) {
        self.message = Some(Message { text, error: true });
    }

    /// Validates, writes and reports whether the window may close.
    fn save(&mut self) -> bool {
        self.recording = None;
        let languages = match general::parse_ocr_languages(&self.ocr_text) {
            Ok(l) => l,
            Err(code) => {
                let text = self
                    .catalog
                    .t_args("settings.general.ocr_invalid", &[("code", &code)]);
                self.error(text);
                return false;
            }
        };
        self.edited.ocr_languages = languages;
        self.edited.palette = Settings::clean_palette(self.edited.palette.iter().copied());
        if let Some((first, second, shortcut)) = self.edited.shortcuts.conflicts().first() {
            let text = self.catalog.t_args(
                "settings.shortcuts.duplicate",
                &[
                    ("shortcut", &shortcut.label(platform::KEY_STYLE)),
                    ("first", &shortcuts::label(&self.catalog, *first)),
                    ("second", &shortcuts::label(&self.catalog, *second)),
                ],
            );
            self.tab = Tab::Shortcuts;
            self.error(text);
            return false;
        }
        if let Err(e) = store::save(&self.paths.settings, &self.edited) {
            tracing::error!(error = %e, "cannot save the settings");
            let text = self
                .catalog
                .t_args("settings.save_failed", &[("error", &e.to_string())]);
            self.error(text);
            return false;
        }
        if let Passphrase::Loaded { stored, edited } = &self.passphrase
            && stored.as_deref().unwrap_or_default() != edited
        {
            let result = if edited.is_empty() {
                platform::delete_secret(PASSPHRASE_SECRET)
            } else {
                platform::write_secret(PASSPHRASE_SECRET, PASSPHRASE_LABEL, edited)
            };
            if let Err(e) = result {
                tracing::error!(error = %e, "cannot store the SCP passphrase");
                let text = self
                    .catalog
                    .t_args("settings.save_failed", &[("error", &e)]);
                self.error(text);
                return false;
            }
        }
        tracing::info!("settings saved");
        // Without a running app there is nobody to tell: it reads the file
        // when it starts.
        if let Err(e) = instance::send(Request::Reload) {
            tracing::debug!(error = %e, "no running instance to reload the settings");
        }
        true
    }

    /// Restores the defaults on the copy being edited.
    fn reset(&mut self) {
        let language = self.edited.language.clone();
        self.edited = Settings::defaults(platform::KEY_STYLE);
        self.ocr_text = self.edited.ocr_languages.join(", ");
        if let Passphrase::Loaded { edited, .. } = &mut self.passphrase {
            edited.clear();
        }
        self.recording = None;
        self.message = None;
        if language != self.edited.language {
            self.catalog = crate::app::catalog_for(&self.edited);
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui) {
        if let Some(m) = &self.message {
            let text = RichText::new(&m.text);
            ui.label(if m.error {
                text.color(ui.visuals().error_fg_color)
            } else {
                text
            });
        }
        ui.horizontal(|ui| {
            if ui.button(self.t("settings.reset")).clicked() {
                self.confirm_reset = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(self.t("settings.save")).clicked() && self.save() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.button(self.t("settings.cancel")).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }

    fn reset_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_reset {
            return;
        }
        let modal = egui::Modal::new(egui::Id::unique("reset")).show(ctx, |ui| {
            ui.heading(self.t("settings.reset_title"));
            ui.label(self.t("settings.reset_question"));
            ui.horizontal(|ui| {
                if ui.button(self.t("settings.yes")).clicked() {
                    self.reset();
                    self.confirm_reset = false;
                }
                if ui.button(self.t("settings.no")).clicked() {
                    self.confirm_reset = false;
                }
            });
        });
        if modal.should_close() {
            self.confirm_reset = false;
        }
    }
}

impl eframe::App for SettingsApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.passphrase.poll();
        if matches!(self.passphrase, Passphrase::Loading(_)) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        let previous_language = self.edited.language.clone();

        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                for tab in Tab::ALL {
                    let label = self.t(tab.key());
                    if ui.selectable_value(&mut self.tab, tab, label).clicked() {
                        self.recording = None;
                    }
                }
            });
        });
        egui::Panel::bottom("buttons").show(ui, |ui| {
            ui.add_space(6.0);
            self.buttons(ui);
            ui.add_space(6.0);
        });
        egui::CentralPanel::default().show(ui, |ui| {
            // The viewer scrolls by itself and fills the rest of the tab.
            if self.tab == Tab::Logs {
                logs::show(self, ui);
                return;
            }
            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                Tab::General => general::show(self, ui),
                Tab::Shortcuts => shortcuts::show(self, ui),
                Tab::Scp => scp::show(self, ui),
                Tab::Notifications => notifications::show(self, ui),
                Tab::Logs => {}
                Tab::About => about::show(self, ui),
            });
        });
        let ctx = ui.ctx().clone();
        self.reset_dialog(&ctx);
        logs::delete_dialog(self, &ctx);
        about::update_dialog(self, &ctx);

        if self.edited.language != previous_language {
            self.catalog = crate::app::catalog_for(&self.edited);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.t("settings.title")));
        }
    }
}

/// A titled group with a grey explanation.
fn section(ui: &mut egui::Ui, title: &str, hint: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(8.0);
    ui.label(RichText::new(title).strong().size(15.0));
    if !hint.is_empty() {
        ui.weak(hint);
    }
    ui.add_space(4.0);
    ui.indent(title, add);
}
