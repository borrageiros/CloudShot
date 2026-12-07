//! Linux integration.
//!
//! Capture strategy, decided at runtime:
//! 1. Wayland session: the `org.freedesktop.portal.Screenshot` portal, which
//!    is the only way to capture native Wayland windows.
//! 2. X11 session, or Wayland where the portal is missing or broken but X11
//!    (XWayland) is reachable: X11 `GetImage`. Under Wayland this may show
//!    native Wayland windows as black, which beats not capturing at all.
//!
//! A user decision (permission denied, dialog cancelled) is never retried
//! through another backend.

mod notify;
mod secret;
mod shortcuts;
mod tray;
mod wayland;
mod x11;

use std::path::Path;
use std::process::Command;

use cloudshot::capture::{CaptureError, Capturer, Desktop};
use cloudshot::model::shortcuts::Shortcut;

pub(crate) use notify::Notifier;
pub(crate) use secret::{delete_secret, read_secret, write_secret};

use super::{Handle, HotkeySink, TraySink, TraySpec};

/// Display servers reachable from this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Session {
    wayland: bool,
    x11: bool,
}

impl Session {
    fn detect() -> Self {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        Self {
            wayland: var("XDG_SESSION_TYPE").eq_ignore_ascii_case("wayland")
                || !var("WAYLAND_DISPLAY").is_empty(),
            x11: !var("DISPLAY").is_empty(),
        }
    }
}

struct LinuxCapturer {
    session: Session,
}

impl Capturer for LinuxCapturer {
    fn name(&self) -> &'static str {
        match self.session {
            Session { wayland: true, .. } => "wayland-portal (x11 fallback)",
            _ => "x11",
        }
    }

    fn capture_desktop(&self) -> Result<Desktop, CaptureError> {
        let Session { wayland, x11 } = self.session;
        if wayland {
            return match wayland::capture() {
                Ok(desktop) => Ok(desktop),
                Err(e @ (CaptureError::PermissionDenied | CaptureError::Cancelled)) => Err(e),
                Err(e) if !x11 => Err(e),
                // Portal missing or broken: try XWayland. Rootless XWayland
                // usually refuses to read the root window, so when that fails
                // too, report both causes.
                Err(portal) => x11::capture().map_err(|xwayland| {
                    CaptureError::Unavailable(format!("{portal}; XWayland fallback: {xwayland}"))
                }),
            };
        }
        if x11 {
            return x11::capture();
        }
        Err(CaptureError::Unavailable(
            "neither WAYLAND_DISPLAY nor DISPLAY is set".into(),
        ))
    }
}

/// Capture backend for this platform.
pub(crate) fn capturer() -> Box<dyn Capturer> {
    Box::new(LinuxCapturer {
        session: Session::detect(),
    })
}

/// Platform tweaks before the event loop is built (none on Linux).
pub(crate) fn configure_event_loop<T>(_builder: &mut winit::event_loop::EventLoopBuilder<T>) {}

/// Publishes the tray icon (StatusNotifierItem over D-Bus).
pub(crate) fn create_tray(spec: TraySpec, sink: TraySink) -> Result<Handle, String> {
    tray::create(spec, sink)
}

/// Registers the global capture hotkey: X11 key grab, or the Wayland
/// GlobalShortcuts portal.
pub(crate) fn register_capture_hotkey(
    shortcut: &Shortcut,
    description: &str,
    sink: HotkeySink,
) -> Result<Handle, String> {
    shortcuts::register(shortcut, description, sink)
}

/// Opens the folder `path` in the file manager.
pub(crate) fn open_folder(path: &Path) -> std::io::Result<()> {
    Command::new("xdg-open").arg(path).spawn().map(drop)
}

/// Opens a file with the desktop's default application.
pub(crate) fn open_in_editor(path: &Path) -> std::io::Result<()> {
    Command::new("xdg-open").arg(path).spawn().map(drop)
}

/// Attributes of the overlay window covering `monitor`.
pub(crate) fn overlay_window_attributes(
    attrs: winit::window::WindowAttributes,
    monitor: &winit::monitor::MonitorHandle,
) -> winit::window::WindowAttributes {
    super::fullscreen_overlay_attributes(attrs, monitor)
}

/// Nothing to adjust once the overlay window exists.
pub(crate) fn prepare_overlay_window(_window: &winit::window::Window) {}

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

/// Distribution packages install into `PATH`; these cover a minimal one.
pub(crate) fn tesseract_locations() -> Vec<std::path::PathBuf> {
    ["/usr/bin", "/usr/local/bin"]
        .iter()
        .map(|d| Path::new(d).join("tesseract"))
        .collect()
}

/// Nothing to do: no console windows on Linux.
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

/// Only Windows versions of CloudShot wrote a `settings.xml`.
pub(crate) fn xml_settings_file() -> Option<std::path::PathBuf> {
    None
}

/// Every frame is sent whole: without a compositor, X11 does not keep the
/// contents of a covered window, and Wayland buffers are usually older
/// than the last frame.
pub(crate) const PRESENT_DAMAGE_ONLY: bool = false;

/// Overlay windows are made for each capture: Wayland cannot hide a window,
/// and X11 window managers may not restore its fullscreen state.
pub(crate) const KEEP_OVERLAY_WINDOWS: bool = false;

/// Standard shortcuts use Ctrl, as other Linux apps do.
pub(crate) const KEY_STYLE: cloudshot::model::shortcuts::KeyStyle =
    cloudshot::model::shortcuts::KeyStyle::Ctrl;

/// Whether clicking a notification runs its action (the `default` action of org.freedesktop.Notifications).
pub(crate) fn notification_clicks() -> bool {
    true
}

/// Where packages put bundled files (`tesseract/`): next to the executable.
pub(crate) fn resource_dir() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
}
