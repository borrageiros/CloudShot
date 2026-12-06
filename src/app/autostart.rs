//! Start at login: `HKCU\...\Run` on Windows, a LaunchAgent on macOS, an
//! XDG autostart entry on Linux.
//!
//! The setting is applied on every launch, so the login item always points
//! at the running executable, under the value name `CloudShot` (the same one
//! earlier versions used, so an update replaces their entry).

use auto_launch::{AutoLaunchBuilder, MacOSLaunchMode, WindowsEnableMode};

/// Applies the setting on a worker thread (registry / file I/O).
pub(crate) fn apply(enabled: bool) {
    // Development and test builds must not register themselves at login.
    if cfg!(debug_assertions) || cfg!(feature = "no-autostart") {
        tracing::debug!(enabled, "autostart skipped in this build");
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("autostart".into())
        .spawn(move || match set(enabled) {
            Ok(()) => tracing::info!(enabled, "autostart applied"),
            Err(e) => tracing::warn!(enabled, error = %e, "cannot apply autostart"),
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "cannot start the autostart thread");
    }
}

fn set(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.to_str().ok_or("executable path is not UTF-8")?;
    let launcher = AutoLaunchBuilder::new()
        .set_app_name("CloudShot")
        .set_app_path(exe)
        .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
        .set_macos_launch_mode(MacOSLaunchMode::LaunchAgent)
        .build()
        .map_err(|e| e.to_string())?;
    if enabled {
        launcher.enable().map_err(|e| e.to_string())
    } else if launcher.is_enabled().map_err(|e| e.to_string())? {
        launcher.disable().map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}
