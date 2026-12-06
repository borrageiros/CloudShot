//! Toast notifications for Windows.
//!
//! An unpackaged app registers its AppUserModelID under
//! `HKCU\Software\Classes\AppUserModelId`, which gives the toast its name
//! and icon without needing a Start Menu shortcut.

use std::path::PathBuf;

use tauri_winrt_notification::Toast;

use crate::platform::{NotifierSpec, OnClick};

/// Kept stable across versions: Windows files notifications and their
/// settings under this ID, and shortcuts of earlier versions carry it.
const APP_ID: &str = "Borrageiros.CloudShot";

/// Shows toasts under the CloudShot AppUserModelID.
pub(crate) struct Notifier;

impl Notifier {
    /// Registers the AppUserModelID (name and icon) for the current user.
    /// Toasts still show without it, under the raw ID, so failures are
    /// only logged.
    pub(crate) fn new(spec: &NotifierSpec) -> Result<Self, String> {
        let icon = write_icon(spec);
        if let Err(e) = register(&spec.app_name, icon.as_ref()) {
            tracing::warn!(error = %e, "cannot register the notification identity");
        }
        Ok(Self)
    }

    /// Shows one toast; `on_click` runs if the user clicks it while the
    /// process runs.
    pub(crate) fn show(
        &self,
        title: &str,
        body: &str,
        on_click: Option<OnClick>,
    ) -> Result<(), String> {
        let mut toast = Toast::new(APP_ID).title(title).text1(body);
        if let Some(f) = on_click {
            // The handler must be `Fn`; the click runs the action once.
            let once = std::sync::Mutex::new(Some(f));
            toast = toast.on_activated(move |_| {
                if let Some(f) = once.lock().ok().and_then(|mut f| f.take()) {
                    f();
                }
                Ok(())
            });
        }
        toast
            .show()
            .map_err(|e| format!("cannot show the toast: {e}"))
    }
}

/// The toast icon must be a file: the bundled PNG is written next to the
/// logs.
fn write_icon(spec: &NotifierSpec) -> Option<PathBuf> {
    let path = spec.data_dir.join("notification-icon.png");
    let current = std::fs::read(&path).ok();
    if current.as_deref() != Some(spec.icon_png) {
        let written = std::fs::create_dir_all(&spec.data_dir)
            .and_then(|()| std::fs::write(&path, spec.icon_png));
        if let Err(e) = written {
            tracing::warn!(error = %e, "cannot write the notification icon");
            return None;
        }
    }
    Some(path)
}

fn register(name: &str, icon: Option<&PathBuf>) -> Result<(), String> {
    let key = windows_registry::CURRENT_USER
        .create(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
        .map_err(|e| e.to_string())?;
    key.set_string("DisplayName", name)
        .map_err(|e| e.to_string())?;
    if let Some(icon) = icon {
        key.set_string("IconUri", icon.to_string_lossy().as_ref())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
