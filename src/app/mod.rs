//! The tray application: event loop, tray, global hotkey, single instance,
//! settings reload and capture orchestration.
//!
//! Runtime model (docs/ARCHITECTURE.md): the main thread runs the winit
//! loop and owns every window. Tray, hotkey, IPC and workers send
//! [`AppEvent`]s through the loop proxy. Slow work never runs here.

mod autostart;
mod child;
mod commands;
pub(crate) mod instance;
pub(crate) mod logging;
pub(crate) mod store;
mod update;
mod upload;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use cloudshot::capture::{CaptureError, Desktop, Image};
use cloudshot::model::shortcuts::Action;
use cloudshot::model::update::Status;
use cloudshot::settings::Settings;
use interprocess::local_socket::Listener;
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Icon, WindowId};

use crate::actions::clipboard::Clipboard;
use crate::actions::notify::Notifications;
use crate::actions::update::UpdateError;
use crate::actions::{Outcome, OutcomeSink};
use crate::i18n::Catalog;
use crate::overlay::{Session, SpareWindows};
use crate::pin::PinWindow;
use crate::platform::{self, Handle, NotifierSpec, TrayAction, TraySpec};
use instance::Request;
use store::Paths;

/// Everything the main thread reacts to.
#[derive(Debug)]
pub(crate) enum AppEvent {
    /// Start a capture (hotkey, tray, `--capture`).
    Capture,
    /// Open the settings (tray).
    OpenSettings,
    /// Quit (tray).
    Exit,
    /// A capture worker finished.
    CaptureFinished(Result<Desktop, CaptureError>),
    /// The settings file changed on disk.
    SettingsChanged(Box<Settings>),
    /// A copy / save worker finished.
    Action(Outcome),
    /// Check for updates now (tray).
    CheckUpdate,
    /// An update check finished; `manual` when the user asked for it.
    UpdateChecked {
        result: Result<Status, UpdateError>,
        manual: bool,
    },
    /// Open the download page (tray).
    OpenDownloadPage,
}

/// How the app was started.
pub(crate) struct Launch {
    /// The single-instance listener (this process is the instance).
    pub(crate) listener: Listener,
    /// `--capture`: capture as soon as the app is up.
    pub(crate) capture_now: bool,
    /// Resolved file locations.
    pub(crate) paths: Paths,
    /// The logger, told about log settings changes.
    pub(crate) log: logging::Logging,
}

/// Runs the tray app until the user exits.
pub(crate) fn run(launch: Launch) -> ExitCode {
    let mut builder = EventLoop::<AppEvent>::with_user_event();
    platform::configure_event_loop(&mut builder);
    let event_loop = match builder.build() {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(error = %e, "cannot create the event loop");
            return ExitCode::FAILURE;
        }
    };
    let proxy = event_loop.create_proxy();

    let ipc_proxy = proxy.clone();
    let reload_path = launch.paths.settings.clone();
    if let Err(e) = instance::serve(launch.listener, move |r| match r {
        Request::Capture => {
            let _ = ipc_proxy.send_event(AppEvent::Capture);
        }
        // Read here, on the instance thread, not on the main thread.
        Request::Reload => {
            if let Some(s) = store::read(&reload_path) {
                let _ = ipc_proxy.send_event(AppEvent::SettingsChanged(Box::new(s)));
            }
        }
        Request::Activate => {}
    }) {
        tracing::error!(error = %e, "cannot serve instance requests");
    }

    let settings = store::load(&launch.paths.settings);
    let watch_proxy = proxy.clone();
    if let Err(e) = store::watch(launch.paths.settings.clone(), move |s| {
        let _ = watch_proxy.send_event(AppEvent::SettingsChanged(Box::new(s)));
    }) {
        tracing::warn!(error = %e, "settings changes will not be picked up");
    }
    autostart::apply(settings.start_with_os);

    let catalog = catalog_for(&settings);
    let notifications = Notifications::start(NotifierSpec {
        app_name: catalog.t("app.name"),
        icon_png: ICON_PNG,
        data_dir: launch.paths.data.clone(),
    });
    launch.log.apply(&settings.log);
    let mut app = App {
        log: launch.log,
        catalog,
        settings,
        proxy,
        tray: None,
        hotkey: None,
        capturing: false,
        capture_started: None,
        spare_windows: SpareWindows::default(),
        overlay: None,
        capture_now: launch.capture_now,
        clipboard: Clipboard::start(),
        notifications,
        pins: Vec::new(),
        overlay_busy: false,
        last_save_dir: None,
        update: None,
        checking_update: false,
    };
    match event_loop.run_app(&mut app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "event loop failed");
            ExitCode::FAILURE
        }
    }
}

struct App {
    log: logging::Logging,
    proxy: EventLoopProxy<AppEvent>,
    settings: Settings,
    catalog: Catalog,
    tray: Option<Handle>,
    hotkey: Option<Handle>,
    /// A capture or its overlay is in progress.
    capturing: bool,
    /// When the current capture was asked for (timings in the log).
    capture_started: Option<Instant>,
    overlay: Option<Session>,
    /// Overlay windows parked between captures.
    spare_windows: SpareWindows,
    capture_now: bool,
    clipboard: Clipboard,
    notifications: Notifications,
    pins: Vec<PinWindow>,
    /// The overlay waits for its save dialog or OCR.
    overlay_busy: bool,
    /// Folder of the last saved capture (this session only).
    last_save_dir: Option<PathBuf>,
    /// Version of a newer release, once the update check found one.
    update: Option<String>,
    /// A check asked for from the tray is running.
    checking_update: bool,
}

impl ApplicationHandler<AppEvent> for App {
    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some(session)) = (cause, &mut self.overlay) {
            session.wake();
        }
        // The tray and the hotkey need a running loop on the main thread
        // (macOS, Windows message pump).
        if cause == StartCause::Init {
            tracing::info!(
                version = env!("CARGO_PKG_VERSION"),
                lang = self.catalog.lang(),
                "CloudShot started"
            );
            self.create_tray();
            self.register_hotkey();
            if std::mem::take(&mut self.capture_now) {
                self.start_capture();
            }
            update::start_check(&self.proxy, false);
        }
    }

    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(i) = self.pins.iter().position(|p| p.id() == id) {
            if self.pins[i].window_event(event) {
                self.pins.remove(i);
                tracing::info!(open = self.pins.len(), "pins left");
            }
            return;
        }
        let Some(session) = self.overlay.as_mut().filter(|s| s.owns(id)) else {
            return;
        };
        if let Some(command) = session.window_event(id, event) {
            self.overlay_command(event_loop, command);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let wakeup = self.overlay.as_ref().and_then(Session::next_wakeup);
        event_loop.set_control_flow(wakeup.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::Capture => self.start_capture(),
            AppEvent::CaptureFinished(result) => self.capture_finished(event_loop, result),
            AppEvent::OpenSettings => child::open_settings(),
            AppEvent::SettingsChanged(s) => self.apply_settings(*s),
            AppEvent::Action(outcome) => self.action_finished(outcome),
            AppEvent::CheckUpdate => self.check_update(),
            AppEvent::UpdateChecked { result, manual } => self.update_checked(result, manual),
            AppEvent::OpenDownloadPage => crate::actions::update::open_download_page(),
            AppEvent::Exit => {
                tracing::info!("exit requested");
                event_loop.exit();
            }
        }
    }
}

impl App {
    fn create_tray(&mut self) {
        // Drop the old icon first so two never show at once.
        self.tray = None;
        let spec = TraySpec {
            tooltip: self.catalog.t("tray.tooltip"),
            capture: self.catalog.t("tray.capture"),
            settings: self.catalog.t("tray.settings"),
            check_update: self.catalog.t("tray.check_update"),
            exit: self.catalog.t("tray.exit"),
            update: self.update_label(),
            icon: tray_icon_image(),
        };
        let proxy = self.proxy.clone();
        let sink = Arc::new(move |action: TrayAction| {
            tracing::info!(?action, "tray menu");
            let event = match action {
                TrayAction::Capture => AppEvent::Capture,
                TrayAction::Settings => AppEvent::OpenSettings,
                TrayAction::CheckUpdate => AppEvent::CheckUpdate,
                TrayAction::Exit => AppEvent::Exit,
                TrayAction::Update => AppEvent::OpenDownloadPage,
            };
            let _ = proxy.send_event(event);
        });
        match platform::create_tray(spec, sink) {
            Ok(handle) => self.tray = Some(handle),
            // The app stays usable without a tray: hotkey + `--settings`.
            Err(e) => tracing::warn!(error = %e, "no tray icon"),
        }
    }

    fn register_hotkey(&mut self) {
        self.hotkey = None;
        let Some(shortcut) = self.settings.shortcuts.get(Action::Capture).cloned() else {
            tracing::info!("no global capture hotkey configured");
            return;
        };
        let proxy = self.proxy.clone();
        let sink = Arc::new(move || {
            tracing::info!("capture hotkey pressed");
            let _ = proxy.send_event(AppEvent::Capture);
        });
        let description = self.catalog.t("hotkey.capture_description");
        match platform::register_capture_hotkey(&shortcut, &description, sink) {
            Ok(handle) => {
                tracing::info!(%shortcut, "global capture hotkey set up");
                self.hotkey = Some(handle);
            }
            Err(e) => {
                tracing::warn!(%shortcut, error = %e, "cannot register the capture hotkey");
                let message = self.catalog.t_args(
                    "error.hotkey",
                    &[("shortcut", &shortcut.label(platform::KEY_STYLE))],
                );
                self.error(&message, None);
            }
        }
    }

    fn start_capture(&mut self) {
        // A capture cannot start while another one is open.
        if self.capturing {
            tracing::debug!("capture already in progress");
            return;
        }
        self.capturing = true;
        self.capture_started = Some(Instant::now());
        for pin in &mut self.pins {
            pin.set_capture_in_progress(true);
        }
        let proxy = self.proxy.clone();
        let spawned = std::thread::Builder::new()
            .name("capture".into())
            .spawn(move || {
                let result = platform::capturer().capture_desktop();
                let _ = proxy.send_event(AppEvent::CaptureFinished(result));
            });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "cannot start the capture thread");
            self.capture_ended();
        }
    }

    fn capture_finished(
        &mut self,
        event_loop: &ActiveEventLoop,
        result: Result<Desktop, CaptureError>,
    ) {
        let desktop = match result {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!(error = %e, "capture failed");
                self.capture_ended();
                // A localised message; the error details go to the log.
                let key = match e {
                    // The user closed the portal dialog: nothing to say.
                    CaptureError::Cancelled => return,
                    CaptureError::PermissionDenied => "error.capture_permission",
                    _ => "error.capture",
                };
                self.error(&self.catalog.t(key), None);
                return;
            }
        };
        tracing::info!(
            width = desktop.image.width,
            height = desktop.image.height,
            monitors = desktop.monitors.len(),
            elapsed_ms = self.capture_started.map(|t| t.elapsed().as_millis()),
            "captured"
        );
        // `capturing` stays set until the overlay closes.
        match Session::open(
            event_loop,
            desktop,
            &self.settings,
            &self.catalog,
            &mut self.spare_windows,
        ) {
            Ok(session) => {
                self.overlay = Some(session);
                // From the shortcut to a visible overlay.
                if let Some(t) = self.capture_started {
                    tracing::info!(total_ms = t.elapsed().as_millis(), "capture ready");
                }
            }
            Err(e) => {
                tracing::error!(error = %e, "cannot open the overlay");
                self.capture_ended();
                self.error(&self.catalog.t("error.overlay"), None);
            }
        }
    }

    fn apply_settings(&mut self, new: Settings) {
        if new == self.settings {
            return;
        }
        tracing::info!("settings reloaded");
        let old = std::mem::replace(&mut self.settings, new);
        if old.language != self.settings.language {
            self.catalog = catalog_for(&self.settings);
            self.create_tray();
        }
        // Only a different key combination is re-registered: re-registering
        // the same one races with its own release on X11.
        if old.shortcuts.get(Action::Capture) != self.settings.shortcuts.get(Action::Capture) {
            self.register_hotkey();
        }
        if old.start_with_os != self.settings.start_with_os {
            autostart::apply(self.settings.start_with_os);
        }
        if old.log != self.settings.log {
            self.log.apply(&self.settings.log);
        }
    }
}

/// The catalogue for the configured language, else the OS one.
pub(crate) fn catalog_for(settings: &Settings) -> Catalog {
    let os = sys_locale::get_locale();
    Catalog::new(settings.language.as_deref(), os.as_deref())
}

/// The bundled app icon.
pub(crate) const ICON_PNG: &[u8] = include_bytes!("../../assets/icons/32x32.png");

/// Sends worker results back to the loop.
fn outcome_sink(proxy: &EventLoopProxy<AppEvent>) -> OutcomeSink {
    let proxy = proxy.clone();
    Arc::new(move |outcome| {
        let _ = proxy.send_event(AppEvent::Action(outcome));
    })
}

/// The window icon (pin windows).
fn window_icon() -> Option<Icon> {
    let image = tray_icon_image();
    Icon::from_rgba(image.rgba, image.width, image.height).ok()
}

/// The tray icon, decoded from the bundled PNG.
fn tray_icon_image() -> Image {
    tiny_skia::Pixmap::decode_png(ICON_PNG)
        .ok()
        .and_then(|p| {
            Image::from_rgba(p.width(), p.height(), cloudshot::render::pixmap_to_rgba(&p))
        })
        .or_else(|| Image::black(32, 32))
        .unwrap_or(Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_tray_icon_decodes() {
        let icon = tray_icon_image();
        assert_eq!((icon.width, icon.height), (32, 32));
    }
}
