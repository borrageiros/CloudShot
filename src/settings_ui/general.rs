//! General tab: startup, language, colour format, default colour, palette,
//! default tool, toolbar position, re-select, history, OCR languages,
//! translation (`translation.rs`) and toolbar buttons.

use cloudshot::model::annotation::Tool;
use cloudshot::model::color::{Color, ColorFormat};
use cloudshot::model::ocr::{OcrModel, is_valid_language};
use cloudshot::settings::{
    MAX_HISTORY_RANGE, MAX_PALETTE_COLORS, Settings, ToolbarItem, ToolbarPosition,
};
use eframe::egui;

use super::{SettingsApp, section};
use crate::i18n;

pub(super) fn show(app: &mut SettingsApp, ui: &mut egui::Ui) {
    let t = |key: &str| app.catalog.t(&format!("settings.general.{key}"));
    let s = &mut app.edited;

    section(ui, &t("startup"), &t("startup_hint"), |ui| {
        ui.checkbox(&mut s.start_with_os, t("start_with_os"));
    });

    section(ui, &t("language"), &t("language_hint"), |ui| {
        let system = t("language_system");
        let languages = i18n::languages();
        let current = s
            .language
            .as_deref()
            .and_then(|code| languages.iter().find(|(c, _)| *c == code))
            .map_or(system.clone(), |(_, name)| name.clone());
        egui::ComboBox::from_id_salt("language")
            .selected_text(current)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut s.language, None, system);
                for (code, name) in &languages {
                    ui.selectable_value(&mut s.language, Some((*code).to_string()), name);
                }
            });
    });

    section(ui, &t("color_picker"), &t("color_picker_hint"), |ui| {
        egui::ComboBox::from_id_salt("color_format")
            .selected_text(s.color_format.as_str())
            .show_ui(ui, |ui| {
                for f in [ColorFormat::Rgb, ColorFormat::Hex, ColorFormat::Hsl] {
                    ui.selectable_value(&mut s.color_format, f, f.as_str());
                }
            });
    });

    section(ui, &t("drawing"), &t("drawing_hint"), |ui| {
        ui.horizontal(|ui| {
            let c = s.default_color;
            let mut rgb = [c.r, c.g, c.b];
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                s.default_color = Color::rgb(rgb[0], rgb[1], rgb[2]);
            }
            ui.monospace(s.default_color.to_hex());
        });
    });

    section(ui, &t("palette"), &t("palette_hint"), |ui| {
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for (i, c) in s.palette.iter_mut().enumerate() {
                let mut rgb = [c.r, c.g, c.b];
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    *c = Color::rgb(rgb[0], rgb[1], rgb[2]);
                }
                if ui
                    .small_button("\u{d7}")
                    .on_hover_text(t("palette_remove"))
                    .clicked()
                {
                    remove = Some(i);
                }
                ui.add_space(8.0);
            }
        });
        if let Some(i) = remove {
            s.palette.remove(i);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let room = s.palette.len() < MAX_PALETTE_COLORS;
            if ui
                .add_enabled(room, egui::Button::new(t("palette_add")))
                .clicked()
            {
                s.palette.push(s.default_color);
            }
            if ui.button(t("palette_reset")).clicked() {
                s.palette = Settings::default().palette;
            }
        });
    });

    section(ui, &t("default_tool"), &t("default_tool_hint"), |ui| {
        let name = |tool: Tool| app.catalog.t(&tool_key(tool));
        egui::ComboBox::from_id_salt("default_tool")
            .selected_text(name(s.default_tool))
            .show_ui(ui, |ui| {
                for tool in Tool::ALL {
                    ui.selectable_value(&mut s.default_tool, tool, name(tool));
                }
            });
    });

    section(
        ui,
        &t("toolbar_position"),
        &t("toolbar_position_hint"),
        |ui| {
            let name =
                |p: ToolbarPosition| t(&format!("position_{}", p.name().to_ascii_lowercase()));
            egui::ComboBox::from_id_salt("toolbar_position")
                .selected_text(name(s.toolbar_position))
                .show_ui(ui, |ui| {
                    for p in ToolbarPosition::ALL {
                        ui.selectable_value(&mut s.toolbar_position, p, name(p));
                    }
                });
        },
    );

    section(ui, &t("capture"), &t("capture_hint"), |ui| {
        ui.checkbox(&mut s.reselect_on_outside_click, t("reselect"));
    });

    section(ui, &t("history"), &t("history_hint"), |ui| {
        ui.add(egui::DragValue::new(&mut s.max_history).range(MAX_HISTORY_RANGE));
    });

    section(ui, &t("ocr"), &t("ocr_hint"), |ui| {
        ui.text_edit_singleline(&mut app.ocr_text);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(t("ocr_model"));
            let name = |m: OcrModel| t(&format!("ocr_model_{}", m.name()));
            egui::ComboBox::from_id_salt("ocr_model")
                .selected_text(name(s.ocr_model))
                .show_ui(ui, |ui| {
                    for m in OcrModel::ALL {
                        ui.selectable_value(&mut s.ocr_model, m, name(m));
                    }
                });
        });
        ui.weak(t("ocr_model_hint"));
    });

    super::translation::show(app, ui);
    let t = |key: &str| app.catalog.t(&format!("settings.general.{key}"));
    let s = &mut app.edited;

    section(ui, &t("toolbar_tools"), &t("toolbar_tools_hint"), |ui| {
        let items: Vec<ToolbarItem> = ToolbarItem::all().collect();
        egui::Grid::new("toolbar_tools")
            .num_columns(3)
            .spacing([24.0, 4.0])
            .show(ui, |ui| {
                for (i, item) in items.iter().enumerate() {
                    let mut visible = !s.hidden_toolbar_items.contains(item);
                    let label = app.catalog.t(&toolbar_key(*item));
                    if ui.checkbox(&mut visible, label).changed() {
                        s.hidden_toolbar_items.retain(|h| h != item);
                        if !visible {
                            s.hidden_toolbar_items.push(*item);
                        }
                    }
                    if i % 3 == 2 {
                        ui.end_row();
                    }
                }
            });
    });
}

/// `toolbar.<tool>` label of a tool.
pub(super) fn tool_key(tool: Tool) -> String {
    toolbar_key(ToolbarItem::Tool(tool))
}

/// `toolbar.<item>` label of a toolbar button (the overlay's tooltips).
fn toolbar_key(item: ToolbarItem) -> String {
    let name = match item {
        ToolbarItem::Tool(Tool::FilledRectangle) => "filled_rectangle",
        ToolbarItem::Color => "color",
        other => other.name(),
    };
    format!("toolbar.{}", name.to_ascii_lowercase())
}

/// The typed OCR languages, or the first invalid code. Commas, spaces and
/// `+` separate codes; an empty field means the defaults.
pub(super) fn parse_ocr_languages(text: &str) -> Result<Vec<String>, String> {
    let codes: Vec<String> = text
        .split([',', ' ', '+'])
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(String::from)
        .collect();
    if let Some(bad) = codes.iter().find(|c| !is_valid_language(c)) {
        return Err(bad.clone());
    }
    if codes.is_empty() {
        return Ok(Settings::default().ocr_languages);
    }
    Ok(codes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_languages_are_split_and_checked() {
        assert_eq!(parse_ocr_languages(" spa, eng ").unwrap(), ["spa", "eng"]);
        assert_eq!(parse_ocr_languages("deu+fra").unwrap(), ["deu", "fra"]);
        assert_eq!(parse_ocr_languages("").unwrap(), ["spa", "eng"]);
        assert_eq!(parse_ocr_languages("eng, sp;a"), Err("sp;a".to_string()));
    }

    #[test]
    fn toolbar_labels_exist() {
        let catalog = i18n::Catalog::new(Some("en"), None);
        for item in ToolbarItem::all() {
            let key = toolbar_key(item);
            assert_ne!(catalog.t(&key), key, "missing {key}");
        }
    }
}
