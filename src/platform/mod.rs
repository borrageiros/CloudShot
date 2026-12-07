//! OS-specific code. Each submodule exposes the same API (`capturer`,
//! `configure_event_loop`, `create_tray`,
//! `register_capture_hotkey`, `open_in_editor`, `open_folder`, `overlay_window_attributes`,
//! `prepare_overlay_window`, `reveal_overlay_window`, `hide_overlay_window`,
//! `cursor_position`,
//! `tesseract_locations`, `hide_console`, `ssh_agent`, `read_secret`,
//! `write_secret`, `delete_secret`, `xml_settings_file`, `notification_clicks`, `resource_dir`, `KEY_STYLE`, `PRESENT_DAMAGE_ONLY`, `KEEP_OVERLAY_WINDOWS`, `Notifier`); the right one is selected at compile time.
//!
//! Rules for this directory: `src/platform/CLAUDE.md`.

use std::any::Any;
use std::path::PathBuf;
use std::sync::Arc;

use cloudshot::capture::Image;

mod global_hotkey_backend;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_notify;
#[cfg(target_os = "macos")]
mod macos_permission;
#[cfg(any(windows, target_os = "macos"))]
mod tray_icon_backend;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_capture;
#[cfg(windows)]
mod windows_ffi;
#[cfg(windows)]
mod windows_notify;
#[cfg(target_os = "macos")]
mod xcap_backend;

#[cfg(target_os = "linux")]
use linux as imp;
#[cfg(target_os = "macos")]
use macos as imp;
#[cfg(windows)]
use windows as imp;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
compile_error!("CloudShot only supports Windows, Linux and macOS");

pub(crate) use imp::{
    KEEP_OVERLAY_WINDOWS, KEY_STYLE, Notifier, PRESENT_DAMAGE_ONLY, capturer, configure_event_loop,
    create_tray, cursor_position, delete_secret, hide_console, hide_overlay_window,
    notification_clicks, open_folder, open_in_editor, overlay_window_attributes,
    prepare_overlay_window, read_secret, register_capture_hotkey, resource_dir,
    reveal_overlay_window, ssh_agent, tesseract_locations, write_secret, xml_settings_file,
};

/// A connected SSH agent (Unix socket, Windows named pipe or Pageant).
pub(crate) type SshAgent = russh::keys::agent::client::AgentClient<
    Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin + 'static>,
>;

/// What every platform's `Notifier::new` needs. Each `Notifier` then
/// offers `show(&self, title, body, on_click: Option<OnClick>) ->
/// Result<(), String>` and lives on the notification worker thread.
/// `on_click` runs when the user clicks the notification, where the
/// platform reports clicks (Linux, Windows; not macOS).
#[derive(Debug, Clone)]
pub(crate) struct NotifierSpec {
    /// Name shown as the sender.
    #[cfg_attr(
        target_os = "macos",
        expect(dead_code, reason = "macOS names the sender after the bundle")
    )]
    pub(crate) app_name: String,
    /// App icon (PNG), for platforms that need it as a file.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "only Windows toasts need the icon as a file")
    )]
    pub(crate) icon_png: &'static [u8],
    /// Per-user data folder where such files may be written.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "only Windows toasts need the icon as a file")
    )]
    pub(crate) data_dir: PathBuf,
}

/// Runs when a notification is clicked, on a platform thread.
pub(crate) type OnClick = Box<dyn FnOnce() + Send>;

/// Keeps an OS resource (tray icon, hotkey registration) alive until dropped.
pub(crate) type Handle = Box<dyn Any>;

/// Tray menu entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrayAction {
    /// Start a capture.
    Capture,
    /// Open the settings.
    Settings,
    /// Check for a newer version now and say what was found.
    CheckUpdate,
    /// Quit the app.
    Exit,
    /// Open the download page of a newer version.
    Update,
}

/// Localised tray texts and icon.
#[derive(Debug, Clone)]
pub(crate) struct TraySpec {
    pub(crate) tooltip: String,
    pub(crate) capture: String,
    pub(crate) settings: String,
    pub(crate) check_update: String,
    pub(crate) exit: String,
    /// Label of the "new version" entry, shown first when an update exists.
    pub(crate) update: Option<String>,
    pub(crate) icon: Image,
}

/// Receives tray actions, possibly on another thread.
pub(crate) type TraySink = Arc<dyn Fn(TrayAction) + Send + Sync>;

/// Called when the global capture hotkey fires, possibly on another thread.
pub(crate) type HotkeySink = Arc<dyn Fn() + Send + Sync>;

/// Build-time platform description.
pub(crate) struct Info {
    pub(crate) os: &'static str,
    pub(crate) arch: &'static str,
    pub(crate) pointer_width: u32,
}

/// Describes the platform this binary was built for.
pub(crate) fn info() -> Info {
    Info {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        pointer_width: usize::BITS,
    }
}

/// Borderless fullscreen on `monitor`, above other windows (Linux).
#[cfg(target_os = "linux")]
fn fullscreen_overlay_attributes(
    attrs: winit::window::WindowAttributes,
    monitor: &winit::monitor::MonitorHandle,
) -> winit::window::WindowAttributes {
    // Position and size too: without a window manager (or before it
    // applies the fullscreen state) the window still covers the monitor.
    attrs
        .with_position(monitor.position())
        .with_inner_size(monitor.size())
        .with_fullscreen(Some(winit::window::Fullscreen::Borderless(Some(
            monitor.clone(),
        ))))
        .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
}
