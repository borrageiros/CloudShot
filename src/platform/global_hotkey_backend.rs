//! Global capture hotkey through the `global-hotkey` crate
//! (`RegisterHotKey` on Windows, Carbon on macOS, `XGrabKey` on X11).
//!
//! Must be called on the thread that runs the event loop on Windows and
//! macOS. On X11 the crate runs its own thread.

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use cloudshot::model::shortcuts::Shortcut;

use super::{Handle, HotkeySink};

struct Registration {
    manager: GlobalHotKeyManager,
    hotkey: HotKey,
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.manager.unregister(self.hotkey);
    }
}

/// Registers `shortcut`; `sink` runs on every press. Dropping the handle
/// unregisters it.
pub(crate) fn register(shortcut: &Shortcut, sink: HotkeySink) -> Result<Handle, String> {
    let hotkey = to_hotkey(shortcut)?;
    let manager = GlobalHotKeyManager::new().map_err(|e| format!("hotkey manager: {e}"))?;
    manager
        .register(hotkey)
        .map_err(|e| format!("cannot register {shortcut}: {e}"))?;
    // The crate keeps its handler in a `OnceCell`: only the first call in
    // the process takes effect and later ones are ignored. That is enough
    // because CloudShot registers a single global hotkey (capture) and every
    // sink sends the same event, so the handler does not filter by id.
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state() == HotKeyState::Pressed {
            sink();
        }
    }));
    Ok(Box::new(Registration { manager, hotkey }))
}

/// Our canonical names (`Ctrl+Shift+PrintScreen`) are a subset of what
/// `global-hotkey` parses.
fn to_hotkey(shortcut: &Shortcut) -> Result<HotKey, String> {
    shortcut
        .to_string()
        .parse::<HotKey>()
        .map_err(|e| format!("unsupported global hotkey {shortcut}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_canonical_key_maps_to_a_hotkey() {
        let mut names: Vec<String> = ('A'..='Z')
            .chain('0'..='9')
            .map(String::from)
            .chain((1..=24).map(|n| format!("F{n}")))
            .chain((0..=9).map(|n| format!("Numpad{n}")))
            .collect();
        names.extend(
            [
                "Escape",
                "Enter",
                "Tab",
                "Space",
                "Backspace",
                "Delete",
                "Insert",
                "Home",
                "End",
                "PageUp",
                "PageDown",
                "Up",
                "Down",
                "Left",
                "Right",
                "PrintScreen",
                "Pause",
                "Minus",
                "Equal",
                "Comma",
                "Period",
                "Slash",
                "Backslash",
                "Semicolon",
                "Quote",
                "BracketLeft",
                "BracketRight",
                "Backquote",
            ]
            .map(String::from),
        );
        for name in names {
            let sc = Shortcut::new(&name).unwrap();
            assert!(to_hotkey(&sc).is_ok(), "{name}");
        }
        let sc: Shortcut = "Ctrl+Shift+Alt+Meta+S".parse().unwrap();
        assert!(to_hotkey(&sc).is_ok());
    }
}
