//! Translates egui key presses into [`Shortcut`]s for the shortcut
//! recorder (the overlay does the same from winit in `overlay/keys.rs`).
//!
//! egui has no key for Print Screen or Pause; those shortcuts are set with
//! the "default" button or by editing `settings.toml`.

use cloudshot::model::shortcuts::{Shortcut, canonical_key};
use eframe::egui::{Event, Key, Modifiers};

/// The shortcut for a key press; `None` for keys CloudShot cannot store.
pub(super) fn shortcut(key: Key, modifiers: Modifiers) -> Option<Shortcut> {
    // Print Screen and Pause cannot be recorded here
    // (egui has no key for them); "Default" restores Print Screen.
    let name = match key {
        Key::Equals | Key::Plus => "Equal",
        Key::OpenBracket => "BracketLeft",
        Key::CloseBracket => "BracketRight",
        Key::Backtick => "Backquote",
        other => other.name(),
    };
    Some(Shortcut {
        ctrl: modifiers.ctrl,
        shift: modifiers.shift,
        alt: modifiers.alt,
        meta: modifiers.mac_cmd,
        key: canonical_key(name)?,
    })
}

/// The shortcut an input event records, if any.
///
/// egui turns Ctrl/Cmd+C, X and V into clipboard events and drops the key
/// press (text fields need them), yet they are default shortcuts: the
/// clipboard events are read back as those keys with the modifiers `held`.
/// A paste with an empty clipboard produces no event, so the release of V
/// counts too.
pub(super) fn recorded(event: &Event, held: Modifiers) -> Option<Shortcut> {
    match event {
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => shortcut(*key, *modifiers),
        Event::Key {
            key: Key::V,
            pressed: false,
            modifiers,
            ..
        } if modifiers.command_only() => shortcut(Key::V, *modifiers),
        Event::Copy => shortcut(Key::C, held),
        Event::Cut => shortcut(Key::X, held),
        Event::Paste(_) | Event::PasteImage(_) => shortcut(Key::V, held),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(key: Key, modifiers: Modifiers) -> Option<String> {
        shortcut(key, modifiers).map(|s| s.to_string())
    }

    #[test]
    fn keys_map_to_canonical_names() {
        assert_eq!(text(Key::Z, Modifiers::CTRL).as_deref(), Some("Ctrl+Z"));
        assert_eq!(
            text(Key::Num1, Modifiers::CTRL | Modifiers::SHIFT).as_deref(),
            Some("Ctrl+Shift+1")
        );
        assert_eq!(
            text(Key::Escape, Modifiers::NONE).as_deref(),
            Some("Escape")
        );
        assert_eq!(
            text(Key::ArrowUp, Modifiers::ALT).as_deref(),
            Some("Alt+Up")
        );
        assert_eq!(text(Key::F12, Modifiers::NONE).as_deref(), Some("F12"));
        assert_eq!(text(Key::Equals, Modifiers::NONE).as_deref(), Some("Equal"));
        assert_eq!(
            text(Key::OpenBracket, Modifiers::NONE).as_deref(),
            Some("BracketLeft")
        );
        assert_eq!(text(Key::Comma, Modifiers::NONE).as_deref(), Some("Comma"));
    }

    #[test]
    fn clipboard_events_record_their_keys() {
        let held = Modifiers::CTRL | Modifiers::COMMAND;
        let text = |event| recorded(&event, held).map(|s| s.to_string());
        assert_eq!(text(Event::Copy).as_deref(), Some("Ctrl+C"));
        assert_eq!(text(Event::Cut).as_deref(), Some("Ctrl+X"));
        assert_eq!(text(Event::Paste("x".into())).as_deref(), Some("Ctrl+V"));
        let release = |key| Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: held,
        };
        assert_eq!(text(release(Key::V)).as_deref(), Some("Ctrl+V"));
        assert_eq!(text(release(Key::A)), None);
    }

    #[test]
    fn unsupported_keys_are_ignored() {
        assert_eq!(text(Key::Copy, Modifiers::NONE), None);
        assert_eq!(text(Key::F30, Modifiers::NONE), None);
    }
}
