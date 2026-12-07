//! macOS integration.

use std::path::Path;
use std::process::Command;

use cloudshot::capture::Capturer;
use cloudshot::model::shortcuts::Shortcut;
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};

pub(crate) use super::macos_notify::Notifier;

use super::{Handle, HotkeySink, TraySink, TraySpec};

/// Capture backend for this platform.
pub(crate) fn capturer() -> Box<dyn Capturer> {
    Box::new(super::macos_permission::PermissionChecked(
        super::xcap_backend::XcapCapturer,
    ))
}

/// Menu-bar-only app: no Dock icon, no app menu; CloudShot lives in the
/// menu bar like it lives in the tray elsewhere.
pub(crate) fn configure_event_loop<T>(builder: &mut winit::event_loop::EventLoopBuilder<T>) {
    builder.with_activation_policy(ActivationPolicy::Accessory);
}

/// Shows the menu bar icon (main thread, event loop running).
pub(crate) fn create_tray(spec: TraySpec, sink: TraySink) -> Result<Handle, String> {
    super::tray_icon_backend::create(spec, sink)
}

/// Registers the global capture hotkey (main thread).
pub(crate) fn register_capture_hotkey(
    shortcut: &Shortcut,
    _description: &str,
    sink: HotkeySink,
) -> Result<Handle, String> {
    super::global_hotkey_backend::register(shortcut, sink)
}

/// Opens the folder `path` in Finder.
pub(crate) fn open_folder(path: &Path) -> std::io::Result<()> {
    Command::new("open").arg(path).spawn().map(drop)
}

/// Opens a text file in the default text editor.
pub(crate) fn open_in_editor(path: &Path) -> std::io::Result<()> {
    Command::new("open").arg("-t").arg(path).spawn().map(drop)
}

/// Attributes of the overlay window covering `monitor`. Native fullscreen
/// would open a new Space with an animation, so the window is placed over
/// the monitor and switched to "simple fullscreen" in
/// [`prepare_overlay_window`].
pub(crate) fn overlay_window_attributes(
    attrs: winit::window::WindowAttributes,
    monitor: &winit::monitor::MonitorHandle,
) -> winit::window::WindowAttributes {
    use winit::platform::macos::WindowAttributesExtMacOS;
    attrs
        .with_position(monitor.position())
        .with_inner_size(monitor.size())
        .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
        .with_has_shadow(false)
}

/// Covers the menu bar and the Dock without changing Space.
pub(crate) fn prepare_overlay_window(window: &winit::window::Window) {
    use winit::platform::macos::WindowExtMacOS;
    if !window.set_simple_fullscreen(true) {
        tracing::warn!("cannot switch the overlay to simple fullscreen");
    }
}

/// Nothing to do: the window is visible from creation.
pub(crate) fn reveal_overlay_window(_window: &winit::window::Window) {}

/// Hides an overlay window (not used: overlay windows are not kept here).
pub(crate) fn hide_overlay_window(window: &winit::window::Window) {
    window.set_visible(false);
}

/// Not read: the overlay picks the pointer up from its first mouse event.
pub(crate) fn cursor_position() -> Option<(i32, i32)> {
    None
}

/// Homebrew (Apple silicon, Intel) and MacPorts. Apps started from the
/// Finder do not get the shell `PATH`.
pub(crate) fn tesseract_locations() -> Vec<std::path::PathBuf> {
    ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"]
        .iter()
        .map(|d| Path::new(d).join("tesseract"))
        .collect()
}

/// Nothing to do: no console windows on macOS.
pub(crate) fn hide_console(_command: &mut Command) {}

/// The SSH agent named by `SSH_AUTH_SOCK`, if one is running.
pub(crate) async fn ssh_agent() -> Option<super::SshAgent> {
    match russh::keys::agent::client::AgentClient::connect_env().await {
        Ok(agent) => Some(agent.dynamic()),
        Err(error) => {
            tracing::debug!(%error, "no SSH agent");
            None
        }
    }
}

/// The secret stored under `name` in the login keychain (service
/// `CloudShot`, account `name`); `None` when there is none.
pub(crate) fn read_secret(name: &str) -> Result<Option<String>, String> {
    /// `errSecItemNotFound`.
    const NOT_FOUND: i32 = -25300;
    match security_framework::passwords::get_generic_password("CloudShot", name) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "the secret is not UTF-8".to_string()),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(format!("keychain: {e}")),
    }
}

/// Stores `value` under `name` in the login keychain, replacing any
/// previous one. (`label` is for keyrings that show one; the keychain names
/// the item after the service.)
pub(crate) fn write_secret(name: &str, _label: &str, value: &str) -> Result<(), String> {
    security_framework::passwords::set_generic_password("CloudShot", name, value.as_bytes())
        .map_err(|e| format!("keychain: {e}"))
}

/// Removes the secret stored under `name`, if any.
pub(crate) fn delete_secret(name: &str) -> Result<(), String> {
    /// `errSecItemNotFound`.
    const NOT_FOUND: i32 = -25300;
    match security_framework::passwords::delete_generic_password("CloudShot", name) {
        Ok(()) => Ok(()),
        Err(e) if e.code() == NOT_FOUND => Ok(()),
        Err(e) => Err(format!("keychain: {e}")),
    }
}

/// Only Windows versions of CloudShot wrote a `settings.xml`.
pub(crate) fn xml_settings_file() -> Option<std::path::PathBuf> {
    None
}

/// The surface never keeps the last frame: every frame is sent whole.
pub(crate) const PRESENT_DAMAGE_ONLY: bool = false;

/// Overlay windows are made for each capture: the simple-fullscreen state
/// of a hidden window is not known to come back.
pub(crate) const KEEP_OVERLAY_WINDOWS: bool = false;

/// Standard shortcuts use Command, as every Mac app does.
pub(crate) const KEY_STYLE: cloudshot::model::shortcuts::KeyStyle =
    cloudshot::model::shortcuts::KeyStyle::Command;

/// Whether clicking a notification runs its action (NSUserNotification clicks need a notification-centre delegate).
pub(crate) fn notification_clicks() -> bool {
    false
}

/// Where packages put bundled files (`tesseract/`): `Contents/Resources` of
/// the app bundle, else (a bare binary) next to the executable.
pub(crate) fn resource_dir() -> Option<std::path::PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))?;
    let resources = exe_dir.join("../Resources");
    Some(if resources.is_dir() {
        resources
    } else {
        exe_dir
    })
}
