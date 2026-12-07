//! Tray icon on Windows and macOS through `tray-icon` / `muda`.
//!
//! Must be created on the main thread once the event loop runs (macOS
//! requirement). Menu and icon events arrive on that thread through the
//! crates' global handlers and are forwarded to the sink.

use std::sync::Arc;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::{Handle, TrayAction, TraySink, TraySpec};

struct Tray {
    _icon: TrayIcon,
}

impl Drop for Tray {
    fn drop(&mut self) {
        MenuEvent::set_event_handler(None);
    }
}

/// Shows the tray icon. The returned handle keeps it alive.
pub(crate) fn create(spec: TraySpec, sink: TraySink) -> Result<Handle, String> {
    let capture = MenuItem::new(&spec.capture, true, None);
    let settings = MenuItem::new(&spec.settings, true, None);
    let check_update = MenuItem::new(&spec.check_update, true, None);
    let exit = MenuItem::new(&spec.exit, true, None);
    let menu = Menu::new();
    let mut ids = vec![
        (capture.id().clone(), TrayAction::Capture),
        (settings.id().clone(), TrayAction::Settings),
        (check_update.id().clone(), TrayAction::CheckUpdate),
        (exit.id().clone(), TrayAction::Exit),
    ];
    if let Some(label) = &spec.update {
        let update = MenuItem::new(label, true, None);
        ids.push((update.id().clone(), TrayAction::Update));
        menu.append_items(&[&update, &PredefinedMenuItem::separator()])
            .map_err(|e| format!("tray menu: {e}"))?;
    }
    menu.append_items(&[
        &capture,
        &settings,
        &check_update,
        &PredefinedMenuItem::separator(),
        &exit,
    ])
    .map_err(|e| format!("tray menu: {e}"))?;

    let menu_sink = sink.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        if let Some((_, action)) = ids.iter().find(|(id, _)| *id == e.id) {
            menu_sink(*action);
        }
    })));
    // Double-clicking the tray icon starts a capture: the quickest way
    // without the keyboard
    // (Windows only; macOS has no double-click on status items).
    // `tray-icon` keeps this handler in a `OnceLock`: only the first call in
    // the process counts. Every tray sends the same events through the same
    // proxy, so the first handler stays valid when the tray is recreated.
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } = e
        {
            sink(TrayAction::Capture);
        }
    }));

    let icon = Icon::from_rgba(spec.icon.rgba.clone(), spec.icon.width, spec.icon.height)
        .map_err(|e| format!("tray icon image: {e}"))?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(&spec.tooltip)
        .with_icon(icon)
        .build()
        .map_err(|e| format!("tray icon: {e}"))?;
    Ok(Box::new(Tray { _icon: tray }))
}
