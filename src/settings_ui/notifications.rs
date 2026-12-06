//! Notifications tab: the master switch and one switch per event, disabled
//! while the master is off.

use eframe::egui;

use super::{SettingsApp, section};

pub(super) fn show(app: &mut SettingsApp, ui: &mut egui::Ui) {
    let t = |key: &str| app.catalog.t(&format!("settings.notifications.{key}"));
    let n = &mut app.edited.notifications;

    section(ui, &t("general"), &t("general_hint"), |ui| {
        ui.checkbox(&mut n.enabled, t("enabled"));
    });
    let enabled = n.enabled;
    section(ui, &t("events"), &t("events_hint"), |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            ui.checkbox(&mut n.copy, t("copy"));
            ui.checkbox(&mut n.save, t("save"));
            ui.checkbox(&mut n.ocr, t("ocr"));
            ui.checkbox(&mut n.scp, t("scp"));
            ui.checkbox(&mut n.pin, t("pin"));
            ui.checkbox(&mut n.color_picker, t("color_picker"));
            ui.checkbox(&mut n.update, t("update"));
        });
    });
}
