//! Shortcuts tab: the global capture hotkey, the overlay actions and the
//! drawing tools, each recorded by clicking it and pressing a combination.
//!
//! Every shortcut, the capture hotkey included, can be reset to its
//! default or removed.

use cloudshot::model::annotation::Tool;
use cloudshot::model::shortcuts::Action;
use eframe::egui::{self, Event, RichText};

use super::{Message, SettingsApp, keys, section};
use crate::i18n::Catalog;
use crate::platform;

/// Overlay actions, in the order the tab lists them.
const ACTIONS: [Action; 9] = [
    Action::Undo,
    Action::Save,
    Action::Copy,
    Action::Pin,
    Action::Ocr,
    Action::Translate,
    Action::Scp,
    Action::ColorPicker,
    Action::Cancel,
];

/// Width of the name column, shared by the three tables so they line up.
const LABEL_WIDTH: f32 = 170.0;

/// Drawing tools, then move selection.
const TOOLS: [Action; 11] = [
    Action::Tool(Tool::Pen),
    Action::Tool(Tool::Eraser),
    Action::Tool(Tool::Rectangle),
    Action::Tool(Tool::FilledRectangle),
    Action::Tool(Tool::Pixelate),
    Action::Tool(Tool::Arrow),
    Action::Tool(Tool::Highlighter),
    Action::Tool(Tool::Line),
    Action::Tool(Tool::Steps),
    Action::Tool(Tool::Text),
    Action::MoveSelection,
];

pub(super) fn show(app: &mut SettingsApp, ui: &mut egui::Ui) {
    record(app, ui);
    let t = |key: &str| app.catalog.t(&format!("settings.shortcuts.{key}"));
    ui.add_space(6.0);
    ui.weak(t("hint"));
    section(ui, &t("global"), "", |ui| {
        table(app, ui, "global", &[Action::Capture])
    });
    let t = |key: &str| app.catalog.t(&format!("settings.shortcuts.{key}"));
    section(ui, &t("actions"), "", |ui| {
        table(app, ui, "actions", &ACTIONS)
    });
    let t = |key: &str| app.catalog.t(&format!("settings.shortcuts.{key}"));
    section(ui, &t("tools"), "", |ui| table(app, ui, "tools", &TOOLS));
}

fn table(app: &mut SettingsApp, ui: &mut egui::Ui, id: &str, actions: &[Action]) {
    egui::Grid::new(id)
        .num_columns(4)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            for &action in actions {
                ui.scope(|ui| {
                    ui.set_min_width(LABEL_WIDTH);
                    ui.label(label(&app.catalog, action));
                });
                let recording = app.recording == Some(action);
                let text = if recording {
                    RichText::new(app.catalog.t("settings.shortcuts.recording")).italics()
                } else {
                    RichText::new(app.edited.shortcuts.get(action).map_or_else(
                        || app.catalog.t("settings.shortcuts.none"),
                        |s| s.label(platform::KEY_STYLE),
                    ))
                    .monospace()
                };
                let button = egui::Button::new(text)
                    .selected(recording)
                    .min_size(egui::vec2(130.0, 0.0));
                if ui.add(button).clicked() {
                    app.recording = if recording { None } else { Some(action) };
                    app.message = None;
                }
                // Each row can go back to its default or be left without a
                // shortcut, so a mistake never needs the whole tab reset.
                if ui
                    .small_button(app.catalog.t("settings.shortcuts.reset_button"))
                    .on_hover_text(app.catalog.t("settings.shortcuts.default"))
                    .clicked()
                {
                    app.edited.shortcuts.set(
                        action,
                        Some(action.default_shortcut_for(platform::KEY_STYLE)),
                    );
                    app.recording = None;
                }
                if ui
                    .small_button(app.catalog.t("settings.shortcuts.clear_button"))
                    .on_hover_text(app.catalog.t("settings.shortcuts.clear"))
                    .clicked()
                {
                    app.edited.shortcuts.set(action, None);
                    app.recording = None;
                }
                ui.end_row();
            }
        });
}

/// Takes the key press for the shortcut being recorded, before any widget
/// sees it (Tab would move the focus, Escape is a valid shortcut).
fn record(app: &mut SettingsApp, ui: &mut egui::Ui) {
    let Some(action) = app.recording else { return };
    let pressed = ui.ctx().input_mut(|input| {
        let mut found = None;
        let held = input.modifiers;
        input.events.retain(|event| match event {
            Event::Key { .. }
            | Event::Text(_)
            | Event::Copy
            | Event::Cut
            | Event::Paste(_)
            | Event::PasteImage(_) => {
                if found.is_none() {
                    found = keys::recorded(event, held);
                }
                false
            }
            _ => true,
        });
        found
    });
    let Some(shortcut) = pressed else { return };
    // A combination used by another overlay action is
    // refused at once. The capture hotkey is global and is not compared.
    let taken = (action != Action::Capture)
        .then(|| {
            app.edited
                .shortcuts
                .iter()
                .find(|(a, s)| *a != action && *a != Action::Capture && *s == Some(&shortcut))
                .map(|(a, _)| a)
        })
        .flatten();
    app.recording = None;
    match taken {
        Some(other) => {
            let text = app.catalog.t_args(
                "settings.shortcuts.in_use",
                &[("action", &label(&app.catalog, other))],
            );
            app.message = Some(Message { text, error: true });
        }
        None => app.edited.shortcuts.set(action, Some(shortcut)),
    }
}

/// The localised name of an action.
pub(super) fn label(catalog: &Catalog, action: Action) -> String {
    let key = match action {
        Action::Capture => "settings.shortcuts.capture".to_string(),
        Action::Undo => "settings.shortcuts.undo".into(),
        Action::Save => "settings.shortcuts.save".into(),
        Action::Copy => "settings.shortcuts.copy".into(),
        Action::Cancel => "settings.shortcuts.cancel".into(),
        Action::Ocr => "settings.shortcuts.ocr".into(),
        Action::Translate => "settings.shortcuts.translate".into(),
        Action::Scp => "settings.shortcuts.scp".into(),
        Action::Pin => "settings.shortcuts.pin".into(),
        Action::ColorPicker => "settings.shortcuts.color_picker".into(),
        Action::MoveSelection => "settings.shortcuts.move".into(),
        Action::Tool(tool) => super::general::tool_key(tool),
    };
    catalog.t(&key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_is_listed_once_with_a_label() {
        let catalog = Catalog::new(Some("en"), None);
        let listed: Vec<Action> = std::iter::once(Action::Capture)
            .chain(ACTIONS)
            .chain(TOOLS)
            .collect();
        for action in Action::all() {
            assert_eq!(
                listed.iter().filter(|a| **a == action).count(),
                1,
                "{action:?}"
            );
            assert!(!label(&catalog, action).contains('.'), "{action:?}");
        }
    }
}
