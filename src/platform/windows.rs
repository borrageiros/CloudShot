//! Windows integration.

use std::path::Path;
use std::process::Command;

use cloudshot::capture::Capturer;
use cloudshot::model::shortcuts::Shortcut;

pub(crate) use super::windows_notify::Notifier;

use super::{Handle, HotkeySink, TraySink, TraySpec};

/// Capture backend for this platform.
pub(crate) fn capturer() -> Box<dyn Capturer> {
    Box::new(super::windows_capture::GdiCapturer)
}

/// Platform tweaks before the event loop is built (none on Windows).
pub(crate) fn configure_event_loop<T>(_builder: &mut winit::event_loop::EventLoopBuilder<T>) {}

/// Shows the tray icon (main thread, event loop running).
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

/// Opens the folder `path` in Explorer.
pub(crate) fn open_folder(path: &Path) -> std::io::Result<()> {
    Command::new("explorer.exe").arg(path).spawn().map(drop)
}

/// Opens a text file for editing. `.toml` has no default handler on
/// Windows, so Notepad (always present) is used.
pub(crate) fn open_in_editor(path: &Path) -> std::io::Result<()> {
    Command::new("notepad.exe").arg(path).spawn().map(drop)
}

/// Attributes of the overlay window covering `monitor`.
///
/// A borderless, topmost window the size of the screen with no taskbar
/// button, not a fullscreen mode. winit's borderless fullscreen
/// shows the window with a title bar first and then restyles it, which
/// flashes an empty window on every capture.
pub(crate) fn overlay_window_attributes(
    attrs: winit::window::WindowAttributes,
    monitor: &winit::monitor::MonitorHandle,
) -> winit::window::WindowAttributes {
    use winit::platform::windows::WindowAttributesExtWindows;
    attrs
        .with_position(monitor.position())
        .with_inner_size(monitor.size())
        .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
        .with_skip_taskbar(true)
        .with_visible(false)
}

/// Maps the overlay window cloaked: it can be drawn but is not shown
/// until [`reveal_overlay_window`]. Without the system's show / hide
/// animations, the capture appears and goes at once.
pub(crate) fn prepare_overlay_window(window: &winit::window::Window) {
    super::windows_ffi::disable_transitions(window);
    super::windows_ffi::set_cloaked(window, true);
    window.set_visible(true);
}

/// Hides an overlay window kept for the next capture. Cloaked first, so it
/// goes at once instead of fading out.
pub(crate) fn hide_overlay_window(window: &winit::window::Window) {
    super::windows_ffi::set_cloaked(window, true);
    window.set_visible(false);
}

/// Shows the overlay window once its first frame is presented.
pub(crate) fn reveal_overlay_window(window: &winit::window::Window) {
    super::windows_ffi::set_cloaked(window, false);
}

/// The mouse position in physical desktop pixels.
pub(crate) fn cursor_position() -> Option<(i32, i32)> {
    super::windows_ffi::cursor_position()
}

/// Where Tesseract installers put it (UB Mannheim: per machine or per
/// user). They do not add it to `PATH`.
pub(crate) fn tesseract_locations() -> Vec<std::path::PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .map(std::path::PathBuf::from)
        .chain(
            std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Programs")),
        )
        .map(|d| d.join("Tesseract-OCR").join("tesseract.exe"))
        .collect()
}

/// Console programs started by a GUI app would open a console window.
pub(crate) fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// The Windows OpenSSH agent (named pipe), else Pageant.
pub(crate) async fn ssh_agent() -> Option<super::SshAgent> {
    use russh::keys::agent::client::AgentClient;
    if let Ok(agent) = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
        return Some(agent.dynamic());
    }
    match AgentClient::connect_pageant().await {
        Ok(agent) => Some(agent.dynamic()),
        Err(error) => {
            tracing::debug!(%error, "no SSH agent");
            None
        }
    }
}

/// The secret stored under `name` in the Credential Manager (generic
/// credential `CloudShot:name`); `None` when there is none.
pub(crate) fn read_secret(name: &str) -> Result<Option<String>, String> {
    super::windows_ffi::read_credential(&format!("CloudShot:{name}"))
}

/// Stores `value` under `name` in the Credential Manager, replacing any
/// previous one.
pub(crate) fn write_secret(name: &str, label: &str, value: &str) -> Result<(), String> {
    super::windows_ffi::write_credential(&format!("CloudShot:{name}"), label, value)
}

/// Removes the secret stored under `name`, if any.
pub(crate) fn delete_secret(name: &str) -> Result<(), String> {
    super::windows_ffi::delete_credential(&format!("CloudShot:{name}"))
}

/// `%APPDATA%\CloudShot\settings.xml`, written by earlier versions of
/// CloudShot.
pub(crate) fn xml_settings_file() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|d| {
        std::path::PathBuf::from(d)
            .join("CloudShot")
            .join("settings.xml")
    })
}

/// The desktop compositor (DWM) keeps every window's last frame, so a frame
/// may send only the area that changed.
pub(crate) const PRESENT_DAMAGE_ONLY: bool = true;

/// Overlay windows are hidden between captures and shown again under the
/// DWM cloak, instead of creating one per monitor on every capture.
pub(crate) const KEEP_OVERLAY_WINDOWS: bool = true;

/// Standard shortcuts use Ctrl, as other Windows apps do.
pub(crate) const KEY_STYLE: cloudshot::model::shortcuts::KeyStyle =
    cloudshot::model::shortcuts::KeyStyle::Ctrl;

/// Whether clicking a notification runs its action (the toast's Activated event).
pub(crate) fn notification_clicks() -> bool {
    true
}

/// Where packages put bundled files (`tesseract/`): next to the executable.
pub(crate) fn resource_dir() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}
