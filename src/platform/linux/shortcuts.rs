//! Global capture hotkey on Linux.
//!
//! - X11: `XGrabKey` through [`global_hotkey_backend`](super::super::global_hotkey_backend).
//! - Wayland: the `org.freedesktop.portal.GlobalShortcuts` portal. The
//!   desktop may ask the user to confirm or change the trigger. Where the
//!   portal is missing (older GNOME, wlroots) the user binds a desktop
//!   shortcut to `cloudshot --capture`, which reaches the running instance.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ashpd::desktop::CreateSessionOptions;
use ashpd::desktop::global_shortcuts::{BindShortcutsOptions, GlobalShortcuts, NewShortcut};
use cloudshot::model::shortcuts::Shortcut;
use futures_util::StreamExt;

use super::Session;
use crate::platform::{Handle, HotkeySink, global_hotkey_backend};

const SHORTCUT_ID: &str = "capture";

/// Stops forwarding portal activations when dropped. The portal session
/// itself lives until the process exits.
struct PortalRegistration(Arc<AtomicBool>);

impl Drop for PortalRegistration {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

pub(crate) fn register(
    shortcut: &Shortcut,
    description: &str,
    sink: HotkeySink,
) -> Result<Handle, String> {
    let session = Session::detect();
    if !session.wayland {
        return global_hotkey_backend::register(shortcut, sink);
    }

    let active = Arc::new(AtomicBool::new(true));
    let trigger = portal_trigger(shortcut);
    let description = description.to_string();
    let flag = active.clone();
    std::thread::Builder::new()
        .name("global-shortcuts".into())
        .spawn(move || {
            let forward = {
                let flag = flag.clone();
                let sink = sink.clone();
                move || {
                    if flag.load(Ordering::Relaxed) {
                        sink();
                    }
                }
            };
            match pollster::block_on(listen(&trigger, &description, &forward)) {
                Ok(()) => tracing::warn!("GlobalShortcuts portal stream ended"),
                Err(e) => tracing::warn!(
                    error = %e,
                    "GlobalShortcuts portal unavailable; bind a desktop shortcut to `cloudshot --capture`"
                ),
            }
        })
        .map_err(|e| format!("cannot start the shortcut thread: {e}"))?;
    Ok(Box::new(PortalRegistration(active)))
}

async fn listen(trigger: &str, description: &str, sink: &dyn Fn()) -> Result<(), ashpd::Error> {
    let portal = GlobalShortcuts::new().await?;
    let session = portal
        .create_session(CreateSessionOptions::default())
        .await?;
    let shortcut = NewShortcut::new(SHORTCUT_ID, description).preferred_trigger(trigger);
    portal
        .bind_shortcuts(&session, &[shortcut], None, BindShortcutsOptions::default())
        .await?
        .response()?;
    tracing::info!(trigger, "global shortcut bound through the portal");
    let mut activated = portal.receive_activated().await?;
    while let Some(event) = activated.next().await {
        if event.shortcut_id() == SHORTCUT_ID {
            sink();
        }
    }
    Ok(())
}

/// Trigger in the XDG shortcuts format (`CTRL+SHIFT+a`, `Print`): modifiers
/// in upper case, then an xkb keysym name.
fn portal_trigger(s: &Shortcut) -> String {
    let mut out = String::new();
    for (on, name) in [
        (s.ctrl, "CTRL"),
        (s.shift, "SHIFT"),
        (s.alt, "ALT"),
        (s.meta, "LOGO"),
    ] {
        if on {
            out.push_str(name);
            out.push('+');
        }
    }
    let key = s.key.as_str();
    let keysym = match key {
        "PrintScreen" => "Print",
        "Enter" => "Return",
        "Backspace" => "BackSpace",
        "PageUp" => "Prior",
        "PageDown" => "Next",
        "Space" => "space",
        "Minus" => "minus",
        "Equal" => "equal",
        "Comma" => "comma",
        "Period" => "period",
        "Slash" => "slash",
        "Backslash" => "backslash",
        "Semicolon" => "semicolon",
        "Quote" => "apostrophe",
        "BracketLeft" => "bracketleft",
        "BracketRight" => "bracketright",
        "Backquote" => "grave",
        _ => "",
    };
    if !keysym.is_empty() {
        out.push_str(keysym);
    } else if let Some(n) = key.strip_prefix("Numpad") {
        out.push_str("KP_");
        out.push_str(n);
    } else if key.len() == 1 {
        out.push_str(&key.to_ascii_lowercase());
    } else {
        // Escape, Tab, Home, End, Insert, Delete, Pause, Up…, F1–F24 share
        // their keysym name.
        out.push_str(key);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trigger(s: &str) -> String {
        portal_trigger(&s.parse().unwrap())
    }

    #[test]
    fn triggers_use_xdg_names() {
        assert_eq!(trigger("PrintScreen"), "Print");
        assert_eq!(trigger("Ctrl+Shift+S"), "CTRL+SHIFT+s");
        assert_eq!(trigger("Alt+Meta+F5"), "ALT+LOGO+F5");
        assert_eq!(trigger("Numpad3"), "KP_3");
        assert_eq!(trigger("Ctrl+Comma"), "CTRL+comma");
    }
}
