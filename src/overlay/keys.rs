//! Translates winit keyboard events into [`Shortcut`]s.
//!
//! Letters and punctuation follow the keyboard layout, so Ctrl+Z is the
//! key labelled Z. Numpad digits keep
//! their own names.

use cloudshot::model::shortcuts::{Shortcut, canonical_key};
use winit::event::KeyEvent;
use winit::keyboard::{Key, ModifiersState, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

/// The shortcut for a key press, or `None` for modifier-only and unknown
/// keys.
pub(crate) fn shortcut(event: &KeyEvent, mods: ModifiersState) -> Option<Shortcut> {
    let key = key_name(&event.key_without_modifiers(), event.physical_key)?;
    Some(Shortcut {
        ctrl: mods.control_key(),
        shift: mods.shift_key(),
        alt: mods.alt_key(),
        meta: mods.super_key(),
        key,
    })
}

/// Canonical key name (see `model::shortcuts::canonical_key`).
fn key_name(key: &Key, physical: PhysicalKey) -> Option<String> {
    if let PhysicalKey::Code(code) = physical {
        let name = format!("{code:?}");
        if name.starts_with("Numpad")
            && let Some(numpad) = canonical_key(&name)
        {
            return Some(numpad);
        }
    }
    match key {
        Key::Character(c) => canonical_key(c),
        // winit names (`ArrowUp`, `PageDown`, `F5`, `PrintScreen`…) are
        // among the aliases `canonical_key` accepts.
        Key::Named(named) => canonical_key(&format!("{named:?}")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::{KeyCode, NamedKey};

    fn name(key: Key, code: KeyCode) -> Option<String> {
        key_name(&key, PhysicalKey::Code(code))
    }

    #[test]
    fn characters_follow_the_layout() {
        // AZERTY: the key labelled Z sits where QWERTY has W.
        assert_eq!(
            name(Key::Character("z".into()), KeyCode::KeyW).as_deref(),
            Some("Z")
        );
        assert_eq!(
            name(Key::Character("1".into()), KeyCode::Digit1).as_deref(),
            Some("1")
        );
        assert_eq!(
            name(Key::Character("-".into()), KeyCode::Minus).as_deref(),
            Some("Minus")
        );
    }

    #[test]
    fn named_keys_map_to_canonical_names() {
        for (named, code, expected) in [
            (NamedKey::Escape, KeyCode::Escape, "Escape"),
            (NamedKey::Enter, KeyCode::Enter, "Enter"),
            (NamedKey::Enter, KeyCode::NumpadEnter, "Enter"),
            (NamedKey::Backspace, KeyCode::Backspace, "Backspace"),
            (NamedKey::ArrowLeft, KeyCode::ArrowLeft, "Left"),
            (NamedKey::PageDown, KeyCode::PageDown, "PageDown"),
            (NamedKey::F5, KeyCode::F5, "F5"),
            (NamedKey::PrintScreen, KeyCode::PrintScreen, "PrintScreen"),
            (NamedKey::Space, KeyCode::Space, "Space"),
            (NamedKey::Delete, KeyCode::Delete, "Delete"),
        ] {
            assert_eq!(
                name(Key::Named(named), code).as_deref(),
                Some(expected),
                "{named:?}"
            );
        }
    }

    #[test]
    fn numpad_digits_keep_their_names() {
        assert_eq!(
            name(Key::Character("5".into()), KeyCode::Numpad5).as_deref(),
            Some("Numpad5")
        );
    }

    #[test]
    fn modifiers_alone_are_not_shortcuts() {
        assert_eq!(
            name(Key::Named(NamedKey::Control), KeyCode::ControlLeft),
            None
        );
        assert_eq!(name(Key::Named(NamedKey::Shift), KeyCode::ShiftLeft), None);
    }
}
