//! SCP tab: host, port, remote folder, key file, passphrase (kept in the
//! OS keychain) and clipboard text.

use eframe::egui;

use super::{Passphrase, SettingsApp, section};

pub(super) fn show(app: &mut SettingsApp, ui: &mut egui::Ui) {
    let t = |key: &str| app.catalog.t(&format!("settings.scp.{key}"));
    let scp = &mut app.edited.scp;

    section(ui, &t("connection"), &t("connection_hint"), |ui| {
        egui::Grid::new("scp_connection")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(t("host"));
                ui.add(
                    egui::TextEdit::singleline(&mut scp.host)
                        .hint_text("root@server.com")
                        .desired_width(300.0),
                );
                ui.end_row();
                ui.label(t("port"));
                ui.add(egui::DragValue::new(&mut scp.port).range(0..=u16::MAX));
                ui.end_row();
                ui.label(t("remote_path"));
                ui.add(
                    egui::TextEdit::singleline(&mut scp.remote_path)
                        .hint_text("/var/www/screenshots/")
                        .desired_width(300.0),
                );
                ui.end_row();
            });
    });

    section(ui, &t("auth"), "", |ui| {
        ui.label(t("key"));
        ui.weak(t("key_hint"));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut scp.key_path).desired_width(300.0));
            if ui.button(t("browse")).clicked()
                && let Some(path) = rfd::FileDialog::new().pick_file()
            {
                scp.key_path = path.display().to_string();
            }
        });
        ui.add_space(6.0);
        ui.label(t("passphrase"));
        ui.weak(t("passphrase_hint"));
        match &mut app.passphrase {
            Passphrase::Loading(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(t("passphrase_loading"));
                });
            }
            Passphrase::Loaded { edited, .. } => {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(edited)
                            .password(!app.show_passphrase)
                            .desired_width(300.0),
                    );
                    ui.checkbox(&mut app.show_passphrase, t("show"));
                });
            }
        }
    });

    section(ui, &t("after"), "", |ui| {
        ui.label(t("clipboard"));
        ui.weak(t("clipboard_hint"));
        ui.add(
            egui::TextEdit::singleline(&mut scp.clipboard_text)
                .hint_text("https://my-server.com/screenshots/<image>")
                .desired_width(f32::INFINITY),
        );
    });
}
